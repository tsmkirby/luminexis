/* P4-45: print the piece offsets the report's table quotes.
 *
 * `p434_colorout_piece_t` in `dtbridge.c` asserts these with `_Static_assert`, which is the
 * enforcement; this probe exists so the numbers can be read out and compared against the shipped
 * module's own `init_pipe` allocation (`p445_pieces.sh`), and so the fourteen-float distance to the
 * old misaligned replica is stated in one place.
 *
 * Build with `p445_offsets.sh`, which sets up the include path the s4 tree needs for
 * `common/dttypes.h`.
 */
#include <stdalign.h>
#include <stddef.h>
#include <stdio.h>

#include "common/dttypes.h"

typedef struct
{
  int type;
  int mode;
  float lut[3][0x10000];
  dt_colormatrix_t cmatrix;
  void *xform;
  float unbounded_coeffs[3][3];
} p445_colorout_piece_t;

/* the replica as P4-34 spelled it */
typedef struct
{
  int type;
  int mode;
  float lut[3][0x10000];
  float cmatrix[4][4];
  void *xform;
  float unbounded_coeffs[3][3];
} p445_colorout_buggy_piece_t;

int main(void)
{
  printf("sizeof(dt_colormatrix_t) = %zu, alignof = %zu\n", sizeof(dt_colormatrix_t),
         alignof(dt_colormatrix_t));
  printf("real:    size %zu  type %zu  mode %zu  lut %zu  cmatrix %zu  xform %zu  unb %zu\n",
         sizeof(p445_colorout_piece_t), offsetof(p445_colorout_piece_t, type),
         offsetof(p445_colorout_piece_t, mode), offsetof(p445_colorout_piece_t, lut),
         offsetof(p445_colorout_piece_t, cmatrix), offsetof(p445_colorout_piece_t, xform),
         offsetof(p445_colorout_piece_t, unbounded_coeffs));
  printf("replica: size %zu  type %zu  mode %zu  lut %zu  cmatrix %zu  xform %zu  unb %zu\n",
         sizeof(p445_colorout_buggy_piece_t), offsetof(p445_colorout_buggy_piece_t, type),
         offsetof(p445_colorout_buggy_piece_t, mode), offsetof(p445_colorout_buggy_piece_t, lut),
         offsetof(p445_colorout_buggy_piece_t, cmatrix),
         offsetof(p445_colorout_buggy_piece_t, xform),
         offsetof(p445_colorout_buggy_piece_t, unbounded_coeffs));
  printf("delta (real - replica) at cmatrix: %zu floats\n",
         (offsetof(p445_colorout_piece_t, cmatrix) - offsetof(p445_colorout_buggy_piece_t, cmatrix)) /
             sizeof(float));
  return 0;
}
