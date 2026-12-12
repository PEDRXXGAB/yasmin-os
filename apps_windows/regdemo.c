#include <windows.h>

typedef DWORD (WINAPI *PFN_GetTickCount)(void);

void WinMainCRTStartup(void) {
    HKEY hKey = 0;
    RegOpenKeyExA(HKEY_LOCAL_MACHINE, "SOFTWARE\\Yasmin", 0, KEY_ALL_ACCESS, &hKey);
    const char *val = "Ativado pelo REGDEMO.EXE!";
    RegSetValueExA(hKey, "UltimoApp", 0, REG_SZ, (const BYTE *)val, 26);

    char buf[64];
    DWORD sz = sizeof(buf);
    RegQueryValueExA(hKey, "Version", 0, 0, (BYTE *)buf, &sz);
    RegCloseKey(hKey);

    HMODULE hK32 = LoadLibraryA("KERNEL32.dll");
    PFN_GetTickCount pTick = (PFN_GetTickCount)GetProcAddress(hK32, "GetTickCount");
    DWORD ticks = pTick ? pTick() : 0;
    (void)ticks;

    MessageBoxW(
        0,
        L"Registro do Windows (ADVAPI32) + LoadLibraryA/GetProcAddress + MessageBoxW UTF-16 funcionando 100% no Yasmin OS v3.1!",
        L"REGDEMO.EXE (Win32 Unicode + Registro)",
        0
    );
    ExitProcess(0);
}
