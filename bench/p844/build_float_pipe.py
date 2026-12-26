"""Isolated build translation for the shipped full-pipe float terminal."""
import ctypes as c
from ctypes import wintypes as w
import json
from pathlib import Path


def build_float_pipe(run, s4: Path, scratch: Path, environment, cpu_module_probe=False,
                     gpu_module_probe=False):
    """Recompile the shipped TU with only its screen backcopy disabled."""
    table = json.loads((s4 / "build/compile_commands.json").read_text(encoding="utf-8"))
    entry = next(row for row in table if row["file"].replace("\\", "/").endswith("/develop/pixelpipe.c"))
    count = c.c_int()
    tokenize = c.windll.shell32.CommandLineToArgvW
    tokenize.argtypes = [w.LPCWSTR, c.POINTER(c.c_int)]
    tokenize.restype = c.POINTER(w.LPWSTR)
    argv = tokenize(entry["command"], c.byref(count))
    if not argv:
        raise c.WinError()
    try:
        command = argv[:count.value]
    finally:
        release = c.windll.kernel32.LocalFree
        release.argtypes = [c.c_void_p]
        release.restype = c.c_void_p
        release(c.cast(argv, c.c_void_p))

    source = (s4 / "src/src/develop/pixelpipe_hb.c").read_text(encoding="utf-8")
    # Keep FULL cache setup, ROI planning, execution and synchronous GPU backcopy
    # unchanged. The caller holds the terminal cache line until the next process call.
    begin = "  //FIXME lock/release cache line instead of copying\n"
    stop = "  pipe->backbuf_width = width;\n"
    if source.count(begin) != 1 or source.count(stop) != 1:
        raise RuntimeError("unexpected shipped FULL terminal source")
    pos = source.index(begin)
    end = source.index(stop, pos)
    original = source[pos:end]
    if "dt_pipe_is_screen(pipe)" not in original or "memcpy(pipe->backbuf, buf" not in original:
        raise RuntimeError("unexpected shipped screen copy")
    source = source[:pos] + (
        "  p844_float_buffer = out_format->datatype == TYPE_FLOAT && out_format->channels == 4 ? buf : NULL;\n"
        "  if(!dt_pipe_is_screen(pipe)) pipe->backbuf = buf;\n"
    ) + source[end:]
    tap = '  dt_show_times_f(&start, "[dev_pixelpipe]", "[%s] processed'
    if source.count(tap) != 1:
        raise RuntimeError("unexpected shipped per-module completion source")
    position = source.index(tap)
    source = source[:position] + (
        "  extern void p844_capture_stage(const char *, const dt_iop_roi_t *, "
        "const dt_iop_buffer_dsc_t *, const void *, void *, int);\n"
        "  p844_capture_stage(module->op, roi_out, *out_format, *output, *cl_mem_output, pipe->devid);\n"
    ) + source[position:]
    # The editor asks the OpenCL pipe to retain the focused module's input.
    # Supply the same focus hint from the replay without attaching a GTK view.
    cache_gui = "                                && dev->gui_attached;"
    focus_gui = "module == dt_dev_gui_module()"
    if source.count(cache_gui) != 1 or source.count(focus_gui) != 2:
        raise RuntimeError("unexpected shipped OpenCL cache focus policy")
    source = source.replace(cache_gui, "                                && (dev->gui_attached || p844_focus_operation);")
    source = source.replace(focus_gui, "(module == dt_dev_gui_module() || "
                            "(p844_focus_operation && !strcmp(module->op, p844_focus_operation)))")
    header = ('#include "common/darktable.h"\nvoid *p844_float_buffer;\n'
              'const char *p844_focus_operation;\n')
    if cpu_module_probe or gpu_module_probe:
        call = "      module->process(module, piece, input, *output, roi_in, roi_out);"
        if source.count(call) != 1:
            raise RuntimeError("unexpected darktable CPU stage entry")
        hook = (Path(__file__).resolve().parents[1] / "p859/cpu_module_capture.h").read_text()
        if gpu_module_probe:
            probe = Path(__file__).resolve().parents[1] / "p863/gpu_capture.h"
            header += "#define P863_GPU_MODULE_PROBE\n" + probe.read_text() + "\n"
        header += hook + "\n"
        source = source.replace(call, (
            "      p859_cpu_module_capture(module, piece, input, roi_in, roi_out, cst_to);\n" + call))
    generated = scratch / "p844_pixelpipe.c"
    generated.write_text(header + source, encoding="utf-8")
    output = scratch / "p844_pixelpipe.o"
    command[command.index("-o") + 1] = str(output)
    command[command.index("-c") + 1] = str(generated)
    run(command, env=environment, cwd=entry["directory"])
    return output

