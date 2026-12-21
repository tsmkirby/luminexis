/* Time the installed darktable OpenCL preview kernels on synthetic input. */
#define CL_TARGET_OPENCL_VERSION 120
#include <CL/cl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void check(cl_int code, const char *step)
{
  if(code == CL_SUCCESS) return;
  fprintf(stderr, "%s: OpenCL error %d\n", step, code);
  exit(1);
}

static int compare_time(const void *a, const void *b)
{
  const cl_ulong x = *(const cl_ulong *)a, y = *(const cl_ulong *)b;
  return (x > y) - (x < y);
}

static void measure(cl_context context, cl_command_queue queue, cl_device_id device,
                    const char *directory, const char *filename, const char *entry,
                    cl_mem input, cl_mem output, int half)
{
  char path[1024], options[1024];
  snprintf(path, sizeof(path), "%s/%s", directory, filename);
  FILE *file = fopen(path, "rb");
  if(!file) { perror(path); exit(1); }
  fseek(file, 0, SEEK_END);
  const size_t size = ftell(file);
  rewind(file);
  char *source = malloc(size);
  if(!source || fread(source, 1, size, file) != size) exit(1);
  fclose(file);
  cl_int error;
  const char *text = source;
  cl_program program = clCreateProgramWithSource(context, 1, &text, &size, &error);
  check(error, "create program");
  free(source);
  snprintf(options, sizeof(options), "-w -DNVIDIA_SM_20=1 -DNVIDIA=1 -I\"%s\"", directory);
  error = clBuildProgram(program, 1, &device, options, NULL, NULL);
  if(error != CL_SUCCESS)
  {
    char log[4096] = {0};
    clGetProgramBuildInfo(program, device, CL_PROGRAM_BUILD_LOG, sizeof(log) - 1, log, NULL);
    fprintf(stderr, "%s\n", log);
    check(error, "build installed kernel");
  }
  cl_kernel kernel = clCreateKernel(program, entry, &error);
  check(error, "create kernel");
  const cl_int width = 768, height = 576, in_width = 2048, in_height = 1536;
  const cl_float scale = 0.375f;
  const cl_uint filters = 0x94949494u;
  check(clSetKernelArg(kernel, 0, sizeof(input), &input), "input image");
  check(clSetKernelArg(kernel, 1, sizeof(output), &output), "output image");
  check(clSetKernelArg(kernel, 2, sizeof(width), &width), "output width");
  check(clSetKernelArg(kernel, 3, sizeof(height), &height), "output height");
  check(clSetKernelArg(kernel, 4, sizeof(in_width), &in_width), "input width");
  check(clSetKernelArg(kernel, 5, sizeof(in_height), &in_height), "input height");
  check(clSetKernelArg(kernel, 6, sizeof(scale), &scale), "scale");
  if(half) check(clSetKernelArg(kernel, 7, sizeof(filters), &filters), "filters");
  const size_t global[] = {width, height};
  cl_ulong durations[11];
  for(int i = 0; i < 14; ++i)
  {
    cl_event event;
    cl_ulong start, end;
    check(clEnqueueNDRangeKernel(queue, kernel, 2, NULL, global, NULL, 0, NULL, &event), "enqueue");
    check(clWaitForEvents(1, &event), "wait");
    check(clGetEventProfilingInfo(event, CL_PROFILING_COMMAND_START, sizeof(start), &start, NULL), "start");
    check(clGetEventProfilingInfo(event, CL_PROFILING_COMMAND_END, sizeof(end), &end, NULL), "end");
    if(i >= 3) durations[i - 3] = end - start;
    clReleaseEvent(event);
  }
  qsort(durations, 11, sizeof(*durations), compare_time);
  printf("%s: %.3f ms median, %.3f ms minimum\n", entry, durations[5] / 1e6, durations[0] / 1e6);
  clReleaseKernel(kernel);
  clReleaseProgram(program);
}

int main(int argc, char **argv)
{
  if(argc != 2) return 2;
  cl_platform_id platforms[16];
  cl_uint count;
  check(clGetPlatformIDs(16, platforms, &count), "list platforms");
  cl_device_id device = NULL;
  for(cl_uint i = 0; i < count && i < 16; ++i)
  {
    char vendor[128] = {0};
    check(clGetPlatformInfo(platforms[i], CL_PLATFORM_VENDOR, sizeof(vendor), vendor, NULL), "vendor");
    if(strstr(vendor, "NVIDIA"))
    {
      check(clGetDeviceIDs(platforms[i], CL_DEVICE_TYPE_GPU, 1, &device, NULL), "get NVIDIA GPU");
      break;
    }
  }
  if(!device) { fputs("NVIDIA OpenCL GPU unavailable\n", stderr); return 1; }
  cl_int error;
  cl_context context = clCreateContext(NULL, 1, &device, NULL, NULL, &error);
  check(error, "create context");
  cl_command_queue queue = clCreateCommandQueue(context, device, CL_QUEUE_PROFILING_ENABLE, &error);
  check(error, "create profiling queue");
  const size_t w = 2048, h = 1536;
  float *pixels = malloc(w * h * sizeof(*pixels));
  if(!pixels) return 1;
  for(size_t y = 0; y < h; ++y)
    for(size_t x = 0; x < w; ++x)
      pixels[y * w + x] = ((int)((17 * x + 31 * y + 7 * x * y) % 173) - 42) / 128.0f;
  const cl_image_format r = {CL_R, CL_FLOAT}, rgba = {CL_RGBA, CL_FLOAT};
  const cl_image_desc full = {.image_type = CL_MEM_OBJECT_IMAGE2D, .image_width = w, .image_height = h};
  const cl_image_desc small = {.image_type = CL_MEM_OBJECT_IMAGE2D, .image_width = 768, .image_height = 576};
  cl_mem input = clCreateImage(context, CL_MEM_READ_ONLY | CL_MEM_COPY_HOST_PTR, &r, &full, pixels, &error);
  check(error, "upload input");
  free(pixels);
  cl_mem output = clCreateImage(context, CL_MEM_WRITE_ONLY, &rgba, &small, NULL, &error);
  check(error, "allocate output");
  measure(context, queue, device, argv[1], "demosaic_ppg.cl", "clip_and_zoom_demosaic_half_size", input, output, 1);
  measure(context, queue, device, argv[1], "demosaic_other.cl", "clip_and_zoom_demosaic_passthrough_monochrome", input, output, 0);
  clReleaseMemObject(output);
  clReleaseMemObject(input);
  clReleaseCommandQueue(queue);
  clReleaseContext(context);
  return 0;
}
