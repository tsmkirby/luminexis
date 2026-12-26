# zd.sh <exe> <camera> <cpu|gpu>
C=C:/Dev/LUMINEXIS/bench/work; case $2 in d750) R=$C/corpus/d750.nef;; d850) R="$C/fullcorpus/nikon/Nikon_-_D850_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF";; xt5) R="$C/fullcorpus/fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF";; esac
T=D:/Dev-temp/luminexis/P8-67/zd; mkdir -p $T; F=$T/fresh-$2-$3-$$; export LX_BENCH_W=1920 LX_BENCH_H=1080 LX_BENCH_SCALE=1 LX_DATA=$F/data LX_LIBRARY_STORE=$F/cat LX_QUIET_CRASH=1 LX_THREADS=32 LX_RUNTIME=C:/Dev/LUMINEXIS/luminexis/runtime
if [ $3 = cpu ]; then export LX_GPU=off LX_PIPELINE=native-cpu; else export LX_TEST_RENDER_ENGINE=native-vulkan; fi
for n in 1 2 3 4; do rm -rf "$F"; timeout 150 $1 --bench-zoom-drag "$R" > $T/$2-$3.txt 2>&1; e=$?; [ $e = 0 ] && break; done; rm -rf "$F"; echo "== $2 $3 exit $e"; grep -E "^zoom-drag|timed out" $T/$2-$3.txt | cut -c1-200
