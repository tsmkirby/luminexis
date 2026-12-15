/* Linker directives travel inside the object, so dependents that pull
   lx_colorequal_luts delay-load libgomp instead of requiring it at process start. */
#ifdef _MSC_VER
#pragma comment(lib, "delayimp.lib")
#pragma comment(linker, "/DELAYLOAD:libgomp-1.dll")
#endif
