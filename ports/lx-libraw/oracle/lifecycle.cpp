#include <cstdio>
#include <fstream>
#include <iterator>
#include <vector>

#include <omp.h>
#include "libraw/libraw.h"

struct Trace {
    LibRaw_progress cancel_at = LIBRAW_PROGRESS_START;
};

static int progress(void *context, LibRaw_progress stage, int iteration, int expected)
{
    std::printf("callback %08x %d %d\n", unsigned(stage), iteration, expected);
    return stage == static_cast<const Trace *>(context)->cancel_at;
}

static void state(const char *operation, const LibRaw &handle, int status)
{
    const auto &raw = handle.imgdata;
    std::printf("%s %d %08x %08x %d %d\n", operation, status,
                raw.progress_flags, raw.process_warnings,
                raw.rawdata.raw_image != nullptr, raw.image != nullptr);
}

struct BorrowedBuffer : LibRaw_buffer_datastream {
    using LibRaw_buffer_datastream::LibRaw_buffer_datastream;
    ~BorrowedBuffer() override { std::puts("destroy external stream"); }
};

int main(int argc, char **argv)
{
    if (argc != 3 || (argv[2][0] != '1' && argv[2][0] != '8') || argv[2][1])
        return 2;
    std::setvbuf(stdout, nullptr, _IONBF, 0);
    omp_set_dynamic(0);
    omp_set_num_threads(argv[2][0] - '0');
    std::ifstream input(argv[1], std::ios::binary);
    std::vector<char> bytes((std::istreambuf_iterator<char>(input)), {});
    if (input.bad() || bytes.empty())
        return 2;

    Trace trace;
    BorrowedBuffer external(bytes.data(), bytes.size());
    LibRaw handle;
    handle.imgdata.rawparams.use_rawspeed = 0;
    handle.imgdata.rawparams.use_dngsdk = 0;
    handle.set_progress_handler(progress, &trace);
    state("unpack before open", handle, handle.unpack());
    state("process before open", handle, handle.dcraw_process());
    state("raw2image before open", handle, handle.raw2image());
    state("open external", handle, handle.open_datastream(&external));
    handle.recycle_datastream();
    state("release external stream", handle, 0);
    state("unpack external", handle, handle.unpack());
    state("unpack twice", handle, handle.unpack());
    state("raw2image external", handle, handle.raw2image());
    if (!handle.imgdata.image)
        return 2;
    const size_t width = handle.imgdata.sizes.iwidth;
    const size_t height = handle.imgdata.sizes.iheight;
    std::printf("raw2image pixels %zu %zu", width, height);
    for (const auto index : {size_t(0), size_t(1), width / 2, width * height - 1})
        for (const auto sample : handle.imgdata.image[index])
            std::printf(" %u", unsigned(sample));
    std::puts("");
    state("process external", handle, handle.dcraw_process());
    handle.imgdata.params.user_qual = 99;
    state("process with AHD fallback", handle, handle.dcraw_process());
    handle.imgdata.params.user_qual = -1;
    state("process again", handle, handle.dcraw_process());
    state("open null stream", handle, handle.open_datastream(nullptr));
    state("reopen as owned buffer", handle, handle.open_buffer(bytes.data(), bytes.size()));
    state("unpack owned", handle, handle.unpack());
    handle.recycle_datastream();
    state("release owned stream", handle, 0);
    state("thumbnail with released stream", handle, handle.unpack_thumb());
    handle.recycle();
    state("recycle", handle, 0);
    state("open for closed unpack", handle, handle.open_buffer(bytes.data(), bytes.size()));
    handle.recycle_datastream();
    state("unpack with released stream", handle, handle.unpack());

    trace.cancel_at = LIBRAW_PROGRESS_PRE_INTERPOLATE;
    state("open for callback cancel", handle, handle.open_buffer(bytes.data(), bytes.size()));
    state("unpack for callback cancel", handle, handle.unpack());
    state("process with callback cancel", handle, handle.dcraw_process());
    trace.cancel_at = LIBRAW_PROGRESS_START;
    state("reopen after callback cancel", handle, handle.open_buffer(bytes.data(), bytes.size()));
    handle.setCancelFlag();
    state("unpack with cancel flag", handle, handle.unpack());
    trace.cancel_at = LIBRAW_PROGRESS_IDENTIFY;
    state("open with callback cancel", handle, handle.open_buffer(bytes.data(), bytes.size()));
    trace.cancel_at = LIBRAW_PROGRESS_START;
    state("reopen after cancel flag", handle, handle.open_buffer(bytes.data(), bytes.size()));
    state("unpack after reopen", handle, handle.unpack());
}
