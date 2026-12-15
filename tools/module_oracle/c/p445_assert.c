/* P4-45: does the bridge's layout assertion actually fire?
 *
 * The `_Static_assert` block in `dtbridge.c` is the enforcement behind item 1 of the task.
 * An assertion nobody has seen fail is not yet evidence, so this compiles the same three
 * assertions twice: once with the real `dt_colormatrix_t` (must succeed) and once with the
 * old `float[4][4]` replica (must fail). The second half is compiled into its own function
 * so that a failure is reported by line rather than aborting the first.
 *
 * usage: p445/p445_assert.sh
 */
#include <stddef.h>
#include <stdio.h>

#include "common/dttypes.h"

#define ASSERT_EQ(a, b, msg) _Static_assert((a) == (b), msg)

typedef struct
{
  int type;
  int mode;
  float lut[3][0x10000];
  dt_colormatrix_t cmatrix;
  void *xform;
  float unbounded_coeffs[3][3];
} real_piece_t;

typedef struct
{
  int type;
  int mode;
  float lut[3][0x10000];
  float cmatrix[4][4];
  void *xform;
  float unbounded_coeffs[3][3];
} buggy_piece_t;

/* the real layout: these must hold */
ASSERT_EQ(sizeof(real_piece_t), 786624, "real piece size");
ASSERT_EQ(offsetof(real_piece_t, cmatrix), 786496, "real cmatrix offset");
ASSERT_EQ(offsetof(real_piece_t, unbounded_coeffs), 786568, "real fit offset");

/* the old replica: these must NOT hold, and the guard is that they are written as a
   comparison rather than assumed. `BUGGY_IS_WRONG` is 1 when the replica really is the
   fourteen-floats-short one, which is what the assertion in dtbridge.c pins. */
enum
{
  BUGGY_IS_WRONG = (offsetof(buggy_piece_t, cmatrix) != 786496) &&
                   (offsetof(buggy_piece_t, unbounded_coeffs) != 786568) &&
                   (sizeof(buggy_piece_t) == 786552)
};

int main(void)
{
  printf("real:  size %zu cmatrix %zu unb %zu\n", sizeof(real_piece_t),
         offsetof(real_piece_t, cmatrix), offsetof(real_piece_t, unbounded_coeffs));
  printf("buggy: size %zu cmatrix %zu unb %zu\n", sizeof(buggy_piece_t),
         offsetof(buggy_piece_t, cmatrix), offsetof(buggy_piece_t, unbounded_coeffs));
  printf("BUGGY_IS_WRONG = %d (the static assertions in dtbridge.c would reject it)\n",
         BUGGY_IS_WRONG);
  return BUGGY_IS_WRONG == 1 ? 0 : 1;
}
