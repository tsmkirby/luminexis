/* Windows test probe. Capture a stage of the shipped single-thread worker. */
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

extern void worker(void *) __asm__("amaze_demosaic._omp_fn.0");
extern void amaze_demosaic(const float *, float *, int, int, uint32_t, float);

enum { TILE = 160 * 160 };
struct probe
{
  size_t instruction;
  unsigned char opcode;
  int planes;
  size_t lanes;
  size_t offsets[6];
};
static const struct probe stages[] = {
  { 0xca9, 0x83, 5, TILE, { 1281920, 0, 102528, 205056, 307584 } },
  { 0x1264, 0x4c, 6, TILE, { 410112, 512640, 615168, 717696, 974208, 1076736 } },
  { 0x2a04, 0x8b, 4, TILE / 2, { 820224, 871552, 1230592, 1179264 } },
  { 0x19ee, 0x83, 2, TILE, { 410112, 512640 } },
  { 0x2a04, 0x8b, 2, TILE / 2, { 1397376, 1384448 } },
  { 0x23a3, 0x49, 1, TILE / 2, { 820224 } },
  { 0x3291, 0x8b, 3, TILE / 2, { 461440, 410112, 102528 } },
  { 0x3443, 0x8b, 2, TILE / 2, { 871552, 102528 } },
  { 0x1dcd, 0xf3, 1, TILE / 2, { 922880 } },
  { 0x2a04, 0x8b, 2, TILE, { 0, 615168 } },
  { 0x519b, 0x83, 2, TILE, { 0, 615168 } },
};
static const struct probe *active;
static unsigned char *address;
static unsigned char original;
static DWORD protection;
static float *output;
static int remaining;

static LONG CALLBACK capture(EXCEPTION_POINTERS *event)
{
  CONTEXT *cpu = event->ContextRecord;
  const DWORD code = event->ExceptionRecord->ExceptionCode;
  if(code == EXCEPTION_SINGLE_STEP && remaining)
  {
    *address = 0xcc;
    FlushInstructionCache(GetCurrentProcess(), address, 1);
    cpu->EFlags &= ~0x100;
    return EXCEPTION_CONTINUE_EXECUTION;
  }
  if(code != EXCEPTION_BREAKPOINT || event->ExceptionRecord->ExceptionAddress != address)
    return EXCEPTION_CONTINUE_SEARCH;

  const uintptr_t allocation = *(const uintptr_t *)(cpu->Rsp + 0x230);
  const unsigned char *base = (const unsigned char *)((allocation + 63) & ~(uintptr_t)63);
  for(int plane = 0; plane < active->planes; ++plane)
  {
    memcpy(output, base + active->offsets[plane], active->lanes * sizeof(float));
    output += active->lanes;
  }
  *address = original;
  FlushInstructionCache(GetCurrentProcess(), address, 1);
  if(--remaining) cpu->EFlags |= 0x100;
  cpu->Rip = (DWORD64)address;
  return EXCEPTION_CONTINUE_EXECUTION;
}

__declspec(dllexport) int capture_amaze_prefix(
    const float *src, float *dst, int width, int height, uint32_t filters,
    float *scratch, int tiles, unsigned int stage, float clip)
{
  /* Stack slot 0x230 holds the allocation address before alignment. */
  if(stage >= sizeof(stages) / sizeof(stages[0])) return -1;
  active = &stages[stage];
  address = (unsigned char *)worker + active->instruction;
  if(*address != active->opcode) return -1;
  if(!VirtualProtect(address, 1, PAGE_EXECUTE_READWRITE, &protection)) return -1;
  void *handler = AddVectoredExceptionHandler(1, capture);
  if(!handler) abort();
  original = *address;
  output = scratch;
  remaining = tiles;
  *address = 0xcc;
  FlushInstructionCache(GetCurrentProcess(), address, 1);
  amaze_demosaic(src, dst, width, height, filters, clip);
  *address = original;
  FlushInstructionCache(GetCurrentProcess(), address, 1);
  RemoveVectoredExceptionHandler(handler);
  VirtualProtect(address, 1, protection, &protection);
  return tiles - remaining;
}
