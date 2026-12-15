#!/usr/bin/env bash
# P4-45: show that the layout assertion is live, not decorative.
#
#   1. build `c/p445_assert.c`, which repeats the assertions `dtbridge.c` makes and also
#      records that the old `float[4][4]` replica still fails them;
#   2. compile a deliberately wrong assertion on the same struct, which must be a compile
#      error - an assertion nobody has seen fail is not evidence.
#
# usage: bash tools/module_oracle/p445/p445_assert.sh
set -u
export PATH="/c/msys64/ucrt64/bin:/usr/bin:$PATH"
cd /c/Dev/LUMINEXIS/tools/module_oracle
S=/c/Dev/LUMINEXIS/spikes/s4_dt_build/src/src
CFLAGS="-O2 -std=gnu99 -I$S $(pkg-config --cflags glib-2.0 gobject-2.0)"

echo "== the assertions, as dtbridge.c makes them"
gcc $CFLAGS c/p445_assert.c -o work/p445_assert.exe && ./work/p445_assert.exe
echo

echo "== a deliberately wrong size on the same struct (this must fail to compile)"
cat > work/p445_assert_neg.c <<'EOF'
#include <stddef.h>
#include "common/dttypes.h"
typedef struct
{
  int type;
  int mode;
  float lut[3][0x10000];
  dt_colormatrix_t cmatrix;
  void *xform;
  float unbounded_coeffs[3][3];
} real_piece_t;
_Static_assert(sizeof(real_piece_t) == 786552, "the old misaligned size");
int main(void) { return 0; }
EOF
if gcc $CFLAGS -c work/p445_assert_neg.c -o work/p445_assert_neg.o 2>work/p445_assert_neg.err; then
  echo "  UNEXPECTED: the wrong assertion compiled"
  exit 1
else
  echo "  as expected, rejected:"
  grep -m1 'static_assert\|static assertion' work/p445_assert_neg.err | sed 's/^/    /'
fi
