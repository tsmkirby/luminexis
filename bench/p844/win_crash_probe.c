#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <dbghelp.h>
#include <inttypes.h>
#include <stdio.h>
#include <string.h>

static void frame(HANDLE process, DWORD64 pc, unsigned index)
{
  IMAGEHLP_MODULE64 module = {0};
  IMAGEHLP_LINE64 line = {0};
  DWORD line_offset = 0;
  DWORD64 symbol_offset = 0;
  union {
    SYMBOL_INFO symbol;
    unsigned char storage[sizeof(SYMBOL_INFO) + MAX_SYM_NAME];
  } symbol = {0};
  module.SizeOfStruct = sizeof(module);
  line.SizeOfStruct = sizeof(line);
  symbol.symbol.SizeOfStruct = sizeof(SYMBOL_INFO);
  symbol.symbol.MaxNameLen = MAX_SYM_NAME;
  const BOOL mapped = SymGetModuleInfo64(process, pc, &module);
  fprintf(stderr, "P844_STACK %u addr=0x%" PRIx64 " %s+0x%" PRIx64,
          index, (uint64_t)pc, mapped ? module.ImageName : "<unknown>",
          (uint64_t)(mapped ? pc - module.BaseOfImage : pc));
  if(SymFromAddr(process, pc, &symbol_offset, &symbol.symbol))
    fprintf(stderr, " %s+0x%" PRIx64, symbol.symbol.Name, (uint64_t)symbol_offset);
  if(SymGetLineFromAddr64(process, pc, &line_offset, &line))
    fprintf(stderr, " %s:%lu", line.FileName, (unsigned long)line.LineNumber);
  fputc('\n', stderr);
}

static void crash(HANDLE process, DWORD id, const EXCEPTION_RECORD *exception)
{
  fprintf(stderr, "P844_FAULT code=0x%08lx pc=%p thread=%lu",
          (unsigned long)exception->ExceptionCode, exception->ExceptionAddress, (unsigned long)id);
  if(exception->NumberParameters >= 2)
    fprintf(stderr, " operation=%" PRIuPTR " address=0x%" PRIxPTR,
            (uintptr_t)exception->ExceptionInformation[0], (uintptr_t)exception->ExceptionInformation[1]);
  fputc('\n', stderr);
  SymSetOptions(SYMOPT_DEFERRED_LOADS | SYMOPT_LOAD_LINES | SYMOPT_UNDNAME |
                SYMOPT_NO_PROMPTS | SYMOPT_FAIL_CRITICAL_ERRORS);
  if(!SymInitializeW(process, L".", TRUE))
  {
    fprintf(stderr, "P844_DEBUG_ERROR SymInitialize %lu\n", (unsigned long)GetLastError());
    return;
  }
  HANDLE thread = OpenThread(THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION, FALSE, id);
  CONTEXT context = {0};
  context.ContextFlags = CONTEXT_FULL;
  if(thread && GetThreadContext(thread, &context))
  {
    STACKFRAME64 walk = {0};
    walk.AddrPC = (ADDRESS64){context.Rip, 0, AddrModeFlat};
    walk.AddrStack = (ADDRESS64){context.Rsp, 0, AddrModeFlat};
    walk.AddrFrame = (ADDRESS64){context.Rbp, 0, AddrModeFlat};
    frame(process, context.Rip, 0);
    for(unsigned i = 1; i <= 48; i++)
    {
      if(!StackWalk64(IMAGE_FILE_MACHINE_AMD64, process, thread, &walk, &context,
                      NULL, SymFunctionTableAccess64, SymGetModuleBase64, NULL) ||
         !walk.AddrPC.Offset) break;
      frame(process, walk.AddrPC.Offset, i);
    }
  }
  else
    frame(process, (DWORD64)(uintptr_t)exception->ExceptionAddress, 0);
  if(thread) CloseHandle(thread);
  SymCleanup(process);
  fflush(stderr);
}

int wmain(int argc, wchar_t **argv)
{
  if(argc != 2) return 125;
  if(!wcscmp(argv[1], L"--exercise"))
  {
    ULONG_PTR detail[] = {0, 0};
    RaiseException(EXCEPTION_ACCESS_VIOLATION, EXCEPTION_NONCONTINUABLE, 2, detail);
    return 125;
  }
  STARTUPINFOW startup = { .cb = sizeof(startup), .dwFlags = STARTF_USESTDHANDLES };
  startup.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
  startup.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
  startup.hStdError = GetStdHandle(STD_ERROR_HANDLE);
  PROCESS_INFORMATION child;
  if(!CreateProcessW(NULL, argv[1], NULL, NULL, TRUE,
                     DEBUG_ONLY_THIS_PROCESS | CREATE_NO_WINDOW, NULL, NULL, &startup, &child))
  {
    fprintf(stderr, "P844_DEBUG_ERROR CreateProcess %lu\n", (unsigned long)GetLastError());
    return 125;
  }
  CloseHandle(child.hThread);
  const ULONGLONG deadline = GetTickCount64() + 570000;
  DWORD exit_code = 125;
  BOOL initial_break = TRUE, exited = FALSE;
  while(!exited && GetTickCount64() < deadline)
  {
    DEBUG_EVENT event;
    if(!WaitForDebugEvent(&event, 1000))
    {
      if(GetLastError() == ERROR_SEM_TIMEOUT) continue;
      fprintf(stderr, "P844_DEBUG_ERROR WaitForDebugEvent %lu\n", (unsigned long)GetLastError());
      break;
    }
    DWORD disposition = DBG_CONTINUE;
    switch(event.dwDebugEventCode)
    {
      case CREATE_PROCESS_DEBUG_EVENT:
        if(event.u.CreateProcessInfo.hFile) CloseHandle(event.u.CreateProcessInfo.hFile);
        break;
      case LOAD_DLL_DEBUG_EVENT:
        if(event.u.LoadDll.hFile) CloseHandle(event.u.LoadDll.hFile);
        break;
      case EXCEPTION_DEBUG_EVENT:
      {
        const EXCEPTION_DEBUG_INFO *error = &event.u.Exception;
        if(initial_break && error->ExceptionRecord.ExceptionCode == EXCEPTION_BREAKPOINT)
          initial_break = FALSE;
        else
        {
          disposition = DBG_EXCEPTION_NOT_HANDLED;
          if(!error->dwFirstChance) crash(child.hProcess, event.dwThreadId, &error->ExceptionRecord);
        }
        break;
      }
      case EXIT_PROCESS_DEBUG_EVENT:
        exit_code = event.u.ExitProcess.dwExitCode;
        exited = TRUE;
        break;
    }
    if(!ContinueDebugEvent(event.dwProcessId, event.dwThreadId, disposition))
    {
      fprintf(stderr, "P844_DEBUG_ERROR ContinueDebugEvent %lu\n", (unsigned long)GetLastError());
      break;
    }
  }
  if(!exited)
  {
    TerminateProcess(child.hProcess, 124);
    fprintf(stderr, "P844_DEBUG_ERROR probe did not reach process exit\n");
    exit_code = 124;
  }
  if(WaitForSingleObject(child.hProcess, 10000) != WAIT_OBJECT_0)
    fprintf(stderr, "P844_DEBUG_ERROR child cleanup did not complete\n");
  CloseHandle(child.hProcess);
  return (int)exit_code;
}
