"""Write darktable 5.6.2 XMPs and a PowerShell runner without starting darktable."""
import struct
import sys
import xml.etree.ElementTree as ET

sys.dont_write_bytecode = True
from build_shipped import BIN, BUILD, D
from real_fixture import RAW

METHODS = {
    'vng': 1024,
    'markesteijn-1': 1025,
    'markesteijn-3': 1026,
    'monochrome': 1027,
    'fdc-hybrid': 1028,
    'fdc-pure': 1028,
    'photosite': 1029,
    'dual': 3074,
}
XML = '''<?xml version="1.0" encoding="UTF-8"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
  <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
    <rdf:Description rdf:about="" xmlns:darktable="http://darktable.sf.net/"
      darktable:xmp_version="5" darktable:raw_params="0"
      darktable:auto_presets_applied="0" darktable:history_end="1">
      <darktable:history><rdf:Seq>
        <rdf:li darktable:num="0" darktable:operation="demosaic" darktable:enabled="1"
          darktable:modversion="6" darktable:params="{parameters}"
          darktable:multi_name="" darktable:multi_name_hand_edited="0" darktable:multi_priority="0" />
      </rdf:Seq></darktable:history>
    </rdf:Description>
  </rdf:RDF>
</x:xmpmeta>
'''


def main():
    dest = D.parent / 'target' / 'bench' / 'darktable'
    dest.mkdir(parents=True, exist_ok=True)
    for mode, method in METHODS.items():
        # dt_iop_demosaic_params_t v6. Color smoothing and capture sharpening are off.
        parameters = struct.pack('<ifiiiffffifi', 0, 0, 0, method, 1, 0.2, 0, 0.4, 0, 8, 0, 0)
        xmp = XML.format(parameters=parameters.hex())
        ET.fromstring(xmp)
        (dest / f'{mode}.xmp').write_text(xmp, encoding='utf-8')
    available = ', '.join(f"'{name}'" for name in METHODS)
    cli = BUILD.parent / 'install/bin/darktable-cli.exe'
    runner = r'''param(
    [ValidateSet(__MODES__)]
    [string[]]$Mode = @(__MODES__),
    [ValidateSet('CPU', 'OpenCL')]
    [string[]]$Backend = @('CPU', 'OpenCL'),
    [int[]]$Threads = @(6),
    [ValidateRange(1, 100)]
    [int]$Repeat = 1
)
$dt = '__CLI__'
$raw = '__RAW__'
$env:Path = '__BIN__;' + $env:Path
$work = Join-Path $PSScriptRoot ('export-' + [DateTime]::UtcNow.ToString('yyyyMMdd-HHmmss-fff'))
New-Item -ItemType Directory -Path $work | Out-Null
foreach ($engine in $Backend) {
    New-Item -ItemType Directory -Path (Join-Path $work "config-$engine"), (Join-Path $work "cache-$engine") | Out-Null
}
foreach ($method in $Mode) {
    $xmp = Join-Path $PSScriptRoot "$method.xmp"
    $isFdc = $method.StartsWith('fdc-')
    $widths = if ($isFdc) { @(1) } else { $Threads }
    foreach ($engine in $Backend) {
        $dtOptions = if ($engine -eq 'CPU') {
            @('--conf', 'opencl=FALSE', '--disable-opencl')
        } else {
            @('--conf', 'opencl=TRUE')
        }
        if ($isFdc) {
            $crossover = if ($method -eq 'fdc-hybrid') { 2147483647 } else { 0 }
            $dtOptions += @('--conf', "plugins/darkroom/demosaic/fdc_xover_iso=$crossover")
        }
        foreach ($n in $widths) {
            foreach ($run in 1..$Repeat) {
                $stem = "$method-$engine-t$n-$run"
                $output = Join-Path $work "$stem.tif"
                $log = Join-Path $work "$stem.log"
                $cliArgs = @(
                    $raw, $xmp, $output, '--width', '0', '--height', '0', '--hq', 'true',
                    '--apply-custom-presets', 'false', '--icc-type', 'LIN_REC2020',
                    '--icc-intent', 'RELATIVE_COLORIMETRIC', '--core', '--threads', "$n",
                    '--configdir', (Join-Path $work "config-$engine"),
                    '--cachedir', (Join-Path $work "cache-$engine"), '--library', ':memory:',
                    '--conf', 'write_sidecar_files=never', '--conf', 'plugins/imageio/format/tiff/bpp=32',
                    '--conf', 'plugins/imageio/format/tiff/compress=0', '-d', 'perf', '-d', 'opencl'
                ) + $dtOptions
                & $dt @cliArgs 2>&1 | Tee-Object -FilePath $log
                if ($LASTEXITCODE -ne 0) { throw "$stem failed with exit code $LASTEXITCODE" }
            }
        }
    }
}
'''
    runner = (runner.replace('__MODES__', available).replace('__CLI__', cli.as_posix())
              .replace('__RAW__', RAW.as_posix()).replace('__BIN__', BIN.as_posix()))
    (dest / 'run.ps1').write_text(runner, encoding='ascii')
    print(dest)


if __name__ == '__main__':
    main()
