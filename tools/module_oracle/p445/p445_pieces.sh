#!/usr/bin/env bash
# P4-45, item 3: the real piece sizes, read out of the shipped plugin DLLs.
#
# Each module's `init_pipe` allocates exactly `sizeof(dt_iop_<op>_data_t)`, and the size
# is the immediate the build itself emitted, so this reads the number rather than
# trusting a transcription. gamma has no init_pipe at all (its allocation line is
# commented out in the source), which is why the harness can never read its data.
set -u
export PATH="/c/msys64/ucrt64/bin:/usr/bin:$PATH"
P=/c/Dev/LUMINEXIS/spikes/s4_dt_build/install/lib/darktable/plugins
for op in flip crop finalscale colorout; do
  D=$P/lib$op.dll
  echo "== $op"
  objdump -d --no-show-raw-insn -M intel "$D" 2>/dev/null \
    | sed -n '/<init_pipe>:/,/^$/p' \
    | grep -E 'call|mov +e[a-d]x,|mov +r(8|9|d|s|c),' | head -10
done
echo "== gamma: $(objdump -t $P/libgamma.dll 2>/dev/null | grep -c init_pipe) init_pipe symbols"
