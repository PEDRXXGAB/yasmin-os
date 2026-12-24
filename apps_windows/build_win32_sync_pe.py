#!/usr/bin/env python3
"""Gera um executavel PE32+ x64 real (apps_windows/winsync.exe) para testar:
  1. GetLastError / SetLastError (isolado por thread)
  2. CreateThread + WaitForSingleObject (timeout 0, timeout 30ms, INFINITE, ja encerrada, invalido)
  3. CloseHandle (valido + duplo fechamento)
  4. TlsAlloc / TlsSetValue / TlsGetValue / TlsFree (isolamento, zero inicial, clear LastError, reuso)
  5. InitializeCriticalSection / EnterCriticalSection / LeaveCriticalSection / DeleteCriticalSection (recursao + 2 threads)
  6. VirtualProtect (sucesso RO->RW com old_protect, falha atomica em faixa invalida, protecao nao suportada)
  7. winprobe (inclui 1 import simulado GetProcessHeap para validar classificacao [SIM])
Compila com `gcc` usando `__attribute__((ms_abi))` e empacota como PE32+ x64 valido.
"""
import os, struct, subprocess, tempfile

IMAGE_BASE = 0x400000
TEXT_RVA = 0x1000
DATA_RVA = 0x3000
IDATA_RVA = 0x4000
FILE_ALIGN = 0x200
SECT_ALIGN = 0x1000

IMPORTS = [
    "ExitProcess",
    "GetStdHandle",
    "WriteFile",
    "GetLastError",
    "SetLastError",
    "CreateThread",
    "WaitForSingleObject",
    "CloseHandle",
    "Sleep",
    "TlsAlloc",
    "TlsSetValue",
    "TlsGetValue",
    "TlsFree",
    "InitializeCriticalSection",
    "EnterCriticalSection",
    "LeaveCriticalSection",
    "DeleteCriticalSection",
    "VirtualAlloc",
    "VirtualProtect",
    "GetProcessHeap",  # propositalmente simulada para validar winprobe [SIM]
]

# Slot table: em IDATA_RVA + 0x140 fica a IAT (sem sobreposicao com a ILT em +0x060).
IAT_VA_BASE = IMAGE_BASE + IDATA_RVA + 0x140
DATA_VA_BASE = IMAGE_BASE + DATA_RVA

def gen_c_source():
    decls = []
    for i, name in enumerate(IMPORTS):
        va = IAT_VA_BASE + i * 8
        decls.append(f"#define IAT_{name} (*((void * volatile *){va:#x}))")
    header = "\n".join(decls)
    return f"""
typedef unsigned int DWORD;
typedef int BOOL;
typedef int LONG;
typedef unsigned long long ULONG_PTR;
typedef void *HANDLE;
typedef void *LPVOID;

{header}

typedef __attribute__((ms_abi)) void (*fn_ExitProcess)(DWORD);
typedef __attribute__((ms_abi)) HANDLE (*fn_GetStdHandle)(DWORD);
typedef __attribute__((ms_abi)) BOOL (*fn_WriteFile)(HANDLE, const void*, DWORD, DWORD*, void*);
typedef __attribute__((ms_abi)) DWORD (*fn_GetLastError)(void);
typedef __attribute__((ms_abi)) void (*fn_SetLastError)(DWORD);
typedef __attribute__((ms_abi)) HANDLE (*fn_CreateThread)(void*, ULONG_PTR, void*, void*, DWORD, DWORD*);
typedef __attribute__((ms_abi)) DWORD (*fn_WaitForSingleObject)(HANDLE, DWORD);
typedef __attribute__((ms_abi)) BOOL (*fn_CloseHandle)(HANDLE);
typedef __attribute__((ms_abi)) void (*fn_Sleep)(DWORD);
typedef __attribute__((ms_abi)) DWORD (*fn_TlsAlloc)(void);
typedef __attribute__((ms_abi)) BOOL (*fn_TlsSetValue)(DWORD, void*);
typedef __attribute__((ms_abi)) void* (*fn_TlsGetValue)(DWORD);
typedef __attribute__((ms_abi)) BOOL (*fn_TlsFree)(DWORD);
typedef __attribute__((ms_abi)) void (*fn_InitCS)(void*);
typedef __attribute__((ms_abi)) void (*fn_EnterCS)(void*);
typedef __attribute__((ms_abi)) void (*fn_LeaveCS)(void*);
typedef __attribute__((ms_abi)) void (*fn_DeleteCS)(void*);
typedef __attribute__((ms_abi)) void* (*fn_VirtualAlloc)(void*, ULONG_PTR, DWORD, DWORD);
typedef __attribute__((ms_abi)) BOOL (*fn_VirtualProtect)(void*, ULONG_PTR, DWORD, DWORD*);

#define c_ExitProcess ((fn_ExitProcess)IAT_ExitProcess)
#define c_GetStdHandle ((fn_GetStdHandle)IAT_GetStdHandle)
#define c_WriteFile ((fn_WriteFile)IAT_WriteFile)
#define c_GetLastError ((fn_GetLastError)IAT_GetLastError)
#define c_SetLastError ((fn_SetLastError)IAT_SetLastError)
#define c_CreateThread ((fn_CreateThread)IAT_CreateThread)
#define c_WaitForSingleObject ((fn_WaitForSingleObject)IAT_WaitForSingleObject)
#define c_CloseHandle ((fn_CloseHandle)IAT_CloseHandle)
#define c_Sleep ((fn_Sleep)IAT_Sleep)
#define c_TlsAlloc ((fn_TlsAlloc)IAT_TlsAlloc)
#define c_TlsSetValue ((fn_TlsSetValue)IAT_TlsSetValue)
#define c_TlsGetValue ((fn_TlsGetValue)IAT_TlsGetValue)
#define c_TlsFree ((fn_TlsFree)IAT_TlsFree)
#define c_InitCS ((fn_InitCS)IAT_InitializeCriticalSection)
#define c_EnterCS ((fn_EnterCS)IAT_EnterCriticalSection)
#define c_LeaveCS ((fn_LeaveCS)IAT_LeaveCriticalSection)
#define c_DeleteCS ((fn_DeleteCS)IAT_DeleteCriticalSection)
#define c_VirtualAlloc ((fn_VirtualAlloc)IAT_VirtualAlloc)
#define c_VirtualProtect ((fn_VirtualProtect)IAT_VirtualProtect)

struct State {{
    HANDLE out;
    unsigned char cs[40];
    volatile LONG counter;
    DWORD tls_idx;
    volatile DWORD worker_err;
    volatile ULONG_PTR worker_tls0;
    volatile ULONG_PTR worker_tls1;
    volatile DWORD worker_param;
    DWORD tid;
    DWORD old_prot;
    DWORD written;
}};

#define ST ((struct State *){DATA_VA_BASE:#x})

static __attribute__((ms_abi)) void win_print(const char *s) {{
    DWORD n = 0;
    while (s[n]) n++;
    c_WriteFile(ST->out, s, n, &ST->written, 0);
}}

static __attribute__((ms_abi)) DWORD worker1(void *param) {{
    ST->worker_param = (DWORD)(ULONG_PTR)param;
    c_SetLastError(0x5678);
    ST->worker_err = c_GetLastError();
    ST->worker_tls0 = (ULONG_PTR)c_TlsGetValue(ST->tls_idx);
    c_TlsSetValue(ST->tls_idx, (void*)0xBBBB);
    ST->worker_tls1 = (ULONG_PTR)c_TlsGetValue(ST->tls_idx);
    c_Sleep(160);
    return 77;
}}

static __attribute__((ms_abi)) DWORD worker_cs(void *param) {{
    (void)param;
    for (int i = 0; i < 200; i++) {{
        c_EnterCS(ST->cs);
        LONG v = ST->counter;
        ST->counter = v + 1;
        c_LeaveCS(ST->cs);
    }}
    return 0;
}}

__attribute__((section(".entry"), ms_abi))
void _start(void) {{
    ST->out = c_GetStdHandle((DWORD)-11);
    ST->counter = 0;
    ST->worker_tls0 = 0xDEAD;

    // 1. TlsAlloc + TlsGetValue zera LastError
    ST->tls_idx = c_TlsAlloc();
    if (ST->tls_idx == 0xFFFFFFFFu) c_ExitProcess(10);
    c_SetLastError(42);
    if (c_TlsGetValue(ST->tls_idx) != 0 || c_GetLastError() != 0) c_ExitProcess(11);
    if (!c_TlsSetValue(ST->tls_idx, (void*)0xAAAA)) c_ExitProcess(12);

    // 2. WaitForSingleObject handle invalido
    if (c_WaitForSingleObject((HANDLE)0xDEAD, 0) != 0xFFFFFFFFu) c_ExitProcess(13);
    if (c_GetLastError() != 6) c_ExitProcess(14);

    // 3. LastError isolado + CreateThread (param) + WaitForSingleObject (0, 30ms, INF, exited)
    c_SetLastError(0x1234);
    HANDLE th = c_CreateThread(0, 0, (void*)worker1, (void*)0xCAFE, 0, &ST->tid);
    if (!th) c_ExitProcess(15);
    if (c_WaitForSingleObject(th, 0) != 0x102u) c_ExitProcess(16);
    if (c_WaitForSingleObject(th, 30) != 0x102u) c_ExitProcess(17);
    if (c_WaitForSingleObject(th, 0xFFFFFFFFu) != 0) c_ExitProcess(18);
    if (c_WaitForSingleObject(th, 0) != 0) c_ExitProcess(19);

    if (c_GetLastError() != 0x1234) c_ExitProcess(20);
    if (ST->worker_param != 0xCAFE) c_ExitProcess(21);
    if (ST->worker_err != 0x5678) c_ExitProcess(22);
    if (ST->worker_tls0 != 0 || ST->worker_tls1 != 0xBBBB) c_ExitProcess(23);
    if ((ULONG_PTR)c_TlsGetValue(ST->tls_idx) != 0xAAAA) c_ExitProcess(24);

    // 4. CloseHandle valido e duplo fechamento
    if (!c_CloseHandle(th)) c_ExitProcess(25);
    if (c_CloseHandle(th) || c_GetLastError() != 6) c_ExitProcess(26);

    // 5. TLS invalido + TlsFree + reuso zerado
    c_TlsGetValue(99);
    if (c_GetLastError() != 87) c_ExitProcess(27);
    if (!c_TlsFree(ST->tls_idx)) c_ExitProcess(28);
    DWORD reused = c_TlsAlloc();
    if (reused != ST->tls_idx || c_TlsGetValue(reused) != 0 || c_GetLastError() != 0) c_ExitProcess(29);
    if (!c_TlsFree(reused)) c_ExitProcess(30);

    // 6. CriticalSection recursiva + 2 threads
    c_InitCS(ST->cs);
    c_EnterCS(ST->cs);
    c_EnterCS(ST->cs);
    c_LeaveCS(ST->cs);
    c_LeaveCS(ST->cs);
    HANDLE th2 = c_CreateThread(0, 0, (void*)worker_cs, 0, 0, &ST->tid);
    if (!th2) c_ExitProcess(31);
    for (int i = 0; i < 200; i++) {{
        c_EnterCS(ST->cs);
        LONG v = ST->counter;
        ST->counter = v + 1;
        c_LeaveCS(ST->cs);
    }}
    if (c_WaitForSingleObject(th2, 0xFFFFFFFFu) != 0) c_ExitProcess(32);
    c_CloseHandle(th2);
    c_DeleteCS(ST->cs);
    if (ST->counter != 400) c_ExitProcess(33);

    // 7. VirtualProtect (RO -> RW old=RO, falha atomica, protecao nao suportada)
    void *p = c_VirtualAlloc(0, 8192, 0x3000, 0x04);
    if (!p) c_ExitProcess(40);
    if (!c_VirtualProtect(p, 4096, 0x02, &ST->old_prot)) c_ExitProcess(41);
    if (!c_VirtualProtect(p, 4096, 0x04, &ST->old_prot) || ST->old_prot != 0x02) c_ExitProcess(42);
    if (c_VirtualProtect(p, 65536, 0x02, &ST->old_prot) || c_GetLastError() != 487) c_ExitProcess(43);
    if (!c_VirtualProtect(p, 4096, 0x04, &ST->old_prot) || ST->old_prot != 0x04) c_ExitProcess(44);
    if (c_VirtualProtect(p, 4096, 0x01, &ST->old_prot) || c_GetLastError() != 87) c_ExitProcess(45);

    const char ok[] = "WINSYNC_OK: LastError+Wait+TLS+CS+VirtualProtect PASS\\n";
    c_WriteFile(ST->out, ok, sizeof(ok) - 1, &ST->written, 0);
    c_ExitProcess(0);
}}
"""

def build_pe(out_path):
    with tempfile.TemporaryDirectory() as td:
        cpath = os.path.join(td, "winsync.c")
        opath = os.path.join(td, "winsync.o")
        elfpath = os.path.join(td, "winsync.elf")
        binpath = os.path.join(td, "winsync.bin")
        ldpath = os.path.join(td, "link.ld")
        open(cpath, "w").write(gen_c_source())
        open(ldpath, "w").write(f"""
SECTIONS {{
  . = {IMAGE_BASE + TEXT_RVA:#x};
  .text : {{ *(.entry) *(.text*) *(.rodata*) }}
  /DISCARD/ : {{ *(.comment) *(.eh_frame*) *(.note*) }}
}}
""")
        subprocess.check_call([
            "gcc", "-O2", "-ffreestanding", "-fno-builtin", "-fno-stack-protector",
            "-fno-pic", "-no-pie", "-mcmodel=small", "-mno-red-zone",
            "-c", cpath, "-o", opath
        ])
        subprocess.check_call([
            "ld", "-T", ldpath, "-o", elfpath, opath
        ])
        subprocess.check_call([
            "objcopy", "-O", "binary", "-j", ".text", elfpath, binpath
        ])
        text_bytes = open(binpath, "rb").read()
        assert len(text_bytes) <= 0x2000, f".text too big: {len(text_bytes)}"

    # Build .idata section (at RVA IDATA_RVA, size 0x1000)
    # Layout:
    #   +0x000: IMAGE_IMPORT_DESCRIPTOR[0] (20 bytes) + null descriptor (20 bytes)
    #   +0x040: "KERNEL32.dll\0"
    #   +0x060: ILT (u64 * (N+1))
    #   +0x100: IAT (u64 * (N+1))
    #   +0x200: IMAGE_IMPORT_BY_NAME entries
    idata = bytearray(0x1000)
    ILT_OFF = 0x060
    IAT_OFF = 0x140
    DLL_OFF = 0x040
    STR_OFF = 0x240
    idata[DLL_OFF:DLL_OFF + 13] = b"KERNEL32.dll\0"
    struct.pack_into("<IIIII", idata, 0,
                     IDATA_RVA + ILT_OFF, 0, 0,
                     IDATA_RVA + DLL_OFF,
                     IDATA_RVA + IAT_OFF)
    cur = STR_OFF
    for i, name in enumerate(IMPORTS):
        ent_rva = IDATA_RVA + cur
        struct.pack_into("<Q", idata, ILT_OFF + i * 8, ent_rva)
        struct.pack_into("<Q", idata, IAT_OFF + i * 8, ent_rva)
        struct.pack_into("<H", idata, cur, 0)
        b = name.encode() + b"\0"
        idata[cur + 2:cur + 2 + len(b)] = b
        cur += 2 + len(b)
        if cur & 1:
            cur += 1

    # PE Headers (0x200 bytes)
    headers = bytearray(FILE_ALIGN)
    headers[0:2] = b"MZ"
    struct.pack_into("<I", headers, 0x3C, 0x40)
    pe = 0x40
    headers[pe:pe + 4] = b"PE\0\0"
    coff = pe + 4
    num_sec = 3
    opt_size = 0xF0
    struct.pack_into("<HHIIIHH", headers, coff,
                     0x8664, num_sec, 0, 0, 0, opt_size, 0x0022)
    opt = coff + 20
    size_of_image = IDATA_RVA + 0x1000
    struct.pack_into("<H", headers, opt, 0x020B)           # PE32+
    struct.pack_into("<I", headers, opt + 16, TEXT_RVA)    # AddressOfEntryPoint
    struct.pack_into("<Q", headers, opt + 24, IMAGE_BASE)  # ImageBase
    struct.pack_into("<I", headers, opt + 32, SECT_ALIGN)
    struct.pack_into("<I", headers, opt + 36, FILE_ALIGN)
    struct.pack_into("<I", headers, opt + 56, size_of_image)
    struct.pack_into("<I", headers, opt + 60, FILE_ALIGN)  # SizeOfHeaders
    struct.pack_into("<H", headers, opt + 68, 3)           # IMAGE_SUBSYSTEM_WINDOWS_CUI
    struct.pack_into("<Q", headers, opt + 72, 0x10000)
    struct.pack_into("<Q", headers, opt + 80, 0x1000)
    struct.pack_into("<I", headers, opt + 108, 16)         # NumberOfRvaAndSizes
    struct.pack_into("<II", headers, opt + 120, IDATA_RVA, 40) # Import Directory

    sec_off = opt + opt_size
    def write_sec(idx, name, vsz, va, rsz, raw, chars):
        o = sec_off + idx * 40
        headers[o:o + 8] = name.encode().ljust(8, b"\0")
        struct.pack_into("<IIIIIIHHI", headers, o + 8, vsz, va, rsz, raw, 0, 0, 0, 0, chars)

    text_padded = text_bytes + b"\0" * (0x2000 - len(text_bytes))
    data_padded = bytes(0x1000)
    write_sec(0, ".text", 0x2000, TEXT_RVA, 0x2000, 0x200, 0x60000020)
    write_sec(1, ".data", 0x1000, DATA_RVA, 0x1000, 0x2200, 0xC0000040)
    write_sec(2, ".idata", 0x1000, IDATA_RVA, 0x1000, 0x3200, 0xC0000040)

    out = bytes(headers) + text_padded + data_padded + bytes(idata)
    open(out_path, "wb").write(out)
    print(f"Built {out_path} ({len(out)} bytes, .text={len(text_bytes)} bytes, {len(IMPORTS)} imports)")

if __name__ == "__main__":
    build_pe("apps_windows/winsync.exe")
