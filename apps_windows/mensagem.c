#include <windows.h>

void WinMainCRTStartup(void) {
    MessageBoxA(
        NULL,
        "Ola do Windows GUI (.EXE) em Ring 3!\n\nEsta janela foi aberta por uma chamada real a USER32.dll!MessageBoxA, traduzida direto para o compositor Windows Vista Aero do Yasmin OS — sem Windows NT!",
        "App Windows GUI - Yasmin OS v0.7",
        MB_OK | MB_ICONINFORMATION
    );
    ExitProcess(0);
}
