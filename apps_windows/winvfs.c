#include <windows.h>

static int slen(const char *s) {
    int n = 0;
    while (s[n]) n++;
    return n;
}

static void print_out(HANDLE hOut, const char *s) {
    DWORD written = 0;
    WriteFile(hOut, s, (DWORD)slen(s), &written, NULL);
}

void mainCRTStartup(void) {
    HANDLE hOut = GetStdHandle(STD_OUTPUT_HANDLE);
    print_out(hOut, "[Win32 VFS] Testando CreateDirectoryA + CreateFileA + SetFilePointer + ReadFile...\n");

    CreateDirectoryA("C:\\DADOS", NULL);

    HANDLE hFile = CreateFileA(
        "C:\\DADOS\\WIN32VFS.TXT",
        GENERIC_READ | GENERIC_WRITE,
        0,
        NULL,
        CREATE_ALWAYS,
        FILE_ATTRIBUTE_NORMAL,
        NULL
    );

    if (hFile == INVALID_HANDLE_VALUE) {
        print_out(hOut, "[Win32 VFS] ERRO ao criar C:\\DADOS\\WIN32VFS.TXT\n");
        ExitProcess(1);
    }

    const char *payload = "Gravado por WINVFS.EXE (Win32 Ring 3) no disco SATA GPT via VFS!\n";
    DWORD written = 0;
    WriteFile(hFile, payload, (DWORD)slen(payload), &written, NULL);

    SetFilePointer(hFile, 0, NULL, FILE_BEGIN);

    char read_buf[128];
    for (int i = 0; i < 128; i++) read_buf[i] = 0;
    DWORD got = 0;
    ReadFile(hFile, read_buf, 120, &got, NULL);
    CloseHandle(hFile);

    print_out(hOut, "[Win32 VFS] Leitura confirmada de C:\\DADOS\\WIN32VFS.TXT:\n  -> ");
    print_out(hOut, read_buf);
    ExitProcess(0);
}
