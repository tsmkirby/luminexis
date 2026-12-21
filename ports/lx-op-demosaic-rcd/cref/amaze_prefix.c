/* Windows test probe. Capture the shipped worker immediately after gradients. */
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

extern void worker(void *) __asm__("amaze_demosaic._omp_fn.0");
extern void amaze_demosaic(const float *, float *, int, int, uint32_t, float);

enum { TILE = 160 * 160, CAPTURE_PLANES = 5, CFA_OFFSET = 1281920 };
static const size_t offsets[CAPTURE_PLANES] = { CFA_OFFSET, 0, 102528, 205056, 307584 };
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
  for(int plane = 0; plane < CAPTURE_PLANES; ++plane)
  {
    memcpy(output, base + offsets[plane], TILE * sizeof(float));
    output += TILE;
  }
  *address = original;
  FlushInstructionCache(GetCurrentProcess(), address, 1);
  if(--remaining) cpu->EFlags |= 0x100;
  cpu->Rip = (DWORD64)address;
  return EXCEPTION_CONTINUE_EXECUTION;
}

__declspec(dllexport) int capture_amaze_prefix(
    const float *src, float *dst, int width, int height, uint32_t filters,
    float *scratch, int tiles)
{
  /* amaze.disasm, worker + 0xca9. The following instruction starts the
     vertical and horizontal color-difference pass. Stack slot 0x230 holds
     the allocation address before the worker's 64-byte alignment. */
  address = (unsigned char *)worker + 0xca9;
  if(*address != 0x83) return -1;
  if(!VirtualProtect(address, 1, PAGE_EXECUTE_READWRITE, &protection)) return -1;
  void *handler = AddVectoredExceptionHandler(1, capture);
  if(!handler) abort();
  original = *address;
  output = scratch;
  remaining = tiles;
  *address = 0xcc;
  FlushInstructionCache(GetCurrentProcess(), address, 1);
  amaze_demosaic(src, dst, width, height, filters, 1.0f);
  *address = original;
  FlushInstructionCache(GetCurrentProcess(), address, 1);
  RemoveVectoredExceptionHandler(handler);
  VirtualProtect(address, 1, protection, &protection);
  return tiles - remaining;
}
