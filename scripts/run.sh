#!/usr/bin/env bash
set -e

echo "=== [1/4] Compilando Yasmin OS v1.1 (VFS + Pipes + GPT) + Utilitarios Ring 3 ==="
python3 -B scripts/build_theme.py
cargo build --release

VM_ISO=yasmin-os.iso
if [[ "${YASMIN_FIREFOX:-0}" == 1 ]]; then
    VM_ISO=yasmin-firefox.iso
fi

# The dedicated disk already contains the desktop utilities.
if [[ "$VM_ISO" == yasmin-os.iso || ( ! -f disk_firefox.img && ! -f disk_c.img ) ]]; then
CFLAGS_ELF="-O2 -ffreestanding -fno-builtin -mno-sse -mno-sse2 -static -nostdlib -no-pie -fno-pie -Wl,--build-id=none -Wl,-z,max-page-size=0x1000"
gcc $CFLAGS_ELF apps_linux/ola.c     -o apps_linux/ola.elf
gcc $CFLAGS_ELF apps_linux/calc.c    -o apps_linux/calc.elf
gcc $CFLAGS_ELF apps_linux/paint.c   -o apps_linux/paint.elf
gcc $CFLAGS_ELF apps_linux/monitor.c -o apps_linux/monitor.elf
gcc $CFLAGS_ELF apps_linux/notepad.c -o apps_linux/notepad.elf
gcc $CFLAGS_ELF apps_linux/sysdemo.c -o apps_linux/sysdemo.elf
gcc $CFLAGS_ELF apps_linux/browser.c -o apps_linux/browser.elf
gcc $CFLAGS_ELF apps_linux/installer.c -o apps_linux/setup.elf
gcc $CFLAGS_ELF apps_linux/snake.c   -o apps_linux/snake.elf
gcc $CFLAGS_ELF apps_linux/httpd.c   -o apps_linux/httpd.elf
gcc $CFLAGS_ELF apps_linux/ftpd.c    -o apps_linux/ftpd.elf
gcc $CFLAGS_ELF apps_linux/msn.c     -o apps_linux/msn.elf
gcc $CFLAGS_ELF apps_linux/ray3d.c   -o apps_linux/ray3d.elf
gcc $CFLAGS_ELF apps_linux/chip8.c   -o apps_linux/chip8.elf
gcc $CFLAGS_ELF apps_linux/piano.c   -o apps_linux/piano.elf
gcc $CFLAGS_ELF apps_linux/tetris.c  -o apps_linux/tetris.elf
gcc $CFLAGS_ELF apps_linux/velha.c   -o apps_linux/velha.elf
gcc $CFLAGS_ELF apps_linux/telnetd.c -o apps_linux/telnetd.elf
gcc $CFLAGS_ELF apps_linux/space.c   -o apps_linux/space.elf
gcc $CFLAGS_ELF apps_linux/synth.c   -o apps_linux/synth.elf
gcc $CFLAGS_ELF apps_linux/breakout.c -o apps_linux/breakout.elf
gcc $CFLAGS_ELF apps_linux/wavlab.c  -o apps_linux/wavlab.elf
gcc $CFLAGS_ELF apps_linux/irc.c     -o apps_linux/irc.elf
gcc $CFLAGS_ELF apps_linux/radio.c   -o apps_linux/radio.elf
gcc $CFLAGS_ELF apps_linux/chess.c   -o apps_linux/chess.elf
gcc $CFLAGS_ELF apps_linux/damas.c   -o apps_linux/damas.elf
gcc $CFLAGS_ELF apps_linux/memoria.c -o apps_linux/memoria.elf
gcc $CFLAGS_ELF apps_linux/draw.c    -o apps_linux/draw.elf
gcc $CFLAGS_ELF apps_linux/racing.c  -o apps_linux/racing.elf
gcc $CFLAGS_ELF apps_linux/solitaire.c -o apps_linux/solitaire.elf
gcc $CFLAGS_ELF apps_linux/photoedit.c -o apps_linux/photoedit.elf
gcc -O2 -static apps_linux/linuxreal.c -o apps_linux/linuxreal.elf
gcc -O2 -static apps_linux/busybox.c   -o apps_linux/busybox.elf
gcc -O2 -static apps_linux/fb0demo.c   -o apps_linux/fb0demo.elf
gcc -O2 -static apps_linux/fbdoom.c    -o apps_linux/fbdoom.elf
gcc -O2 -static apps_linux/wlclient.c  -o apps_linux/wlclient.elf
gcc -O2 -static apps_linux/posixnet.c  -o apps_linux/posixnet.elf
gcc -O2 -static apps_linux/pacoca_test.c -o apps_linux/pacocat.elf
gcc -O2 -ffreestanding -fno-builtin -mno-sse -mno-sse2 -fPIC -fvisibility=hidden -shared -nostdlib -Wl,-Bsymbolic -Wl,--build-id=none -Wl,-z,max-page-size=0x1000 apps_linux/yld.c -o apps_linux/yld.so
gcc -O2 -ffreestanding -fno-builtin -mno-sse -mno-sse2 -fPIC -pie -nostdlib -Wl,--dynamic-linker=/LINUX/YLD.SO -Wl,--build-id=none -Wl,-z,max-page-size=0x1000 apps_linux/dyntest.c -o apps_linux/dyntest.elf
gcc -O2 apps_linux/dynglibc.c -o apps_linux/dynglibc.elf
if [ -f /usr/lib/x86_64-linux-gnu/libwayland-client.so.0 ]; then
    gcc -O2 apps_linux/wlreal.c /usr/lib/x86_64-linux-gnu/libwayland-client.so.0 -Wl,--no-as-needed -o apps_linux/wlreal.elf
fi
if [ -f /usr/lib/x86_64-linux-gnu/libcairo.so.2 ] && [ -f /usr/lib/x86_64-linux-gnu/libglib-2.0.so.0 ]; then
    gcc -O2 apps_linux/glib_cairo.c /usr/lib/x86_64-linux-gnu/libcairo.so.2 /usr/lib/x86_64-linux-gnu/libglib-2.0.so.0 -Wl,--no-as-needed -o apps_linux/glib_cairo.elf
fi
if [ -f /usr/lib/x86_64-linux-gnu/libgtk-3.so.0 ] && [ -f /usr/lib/x86_64-linux-gnu/libgdk-3.so.0 ]; then
    gcc -O2 apps_linux/gtk3_real.c /usr/lib/x86_64-linux-gnu/libgtk-3.so.0 /usr/lib/x86_64-linux-gnu/libgdk-3.so.0 -Wl,--no-as-needed -o apps_linux/gtk3_real.elf
fi

x86_64-w64-mingw32-gcc -O2 -ffreestanding -fno-builtin -nostdlib -shared -e DllMain apps_windows/yasminrt.c -lkernel32 -Wl,--out-implib,apps_windows/libyasminrt.a -o apps_windows/yasminrt.dll
x86_64-w64-mingw32-gcc -O2 -ffreestanding -fno-builtin -nostdlib -e mainCRTStartup -Wl,--subsystem,console apps_windows/dlltest.c -Lapps_windows -lyasminrt -lkernel32 -o apps_windows/dlltest.exe
gcc $CFLAGS_ELF apps_linux/ls.c      -o apps_linux/ls.elf
gcc $CFLAGS_ELF apps_linux/cat.c     -o apps_linux/cat.elf
gcc $CFLAGS_ELF apps_linux/wc.c      -o apps_linux/wc.elf

x86_64-w64-mingw32-gcc -O2 -ffreestanding -fno-builtin -nostdlib -e mainCRTStartup -Wl,--subsystem,console apps_windows/olawin.c   -lkernel32 -o apps_windows/olawin.exe
x86_64-w64-mingw32-gcc -O2 -ffreestanding -fno-builtin -nostdlib -e mainCRTStartup -Wl,--subsystem,console apps_windows/wininfo.c  -lkernel32 -o apps_windows/wininfo.exe
x86_64-w64-mingw32-gcc -O2 -ffreestanding -fno-builtin -nostdlib -e mainCRTStartup -Wl,--subsystem,console apps_windows/winvfs.c   -lkernel32 -o apps_windows/winvfs.exe
x86_64-w64-mingw32-gcc -O2 -ffreestanding -fno-builtin -nostdlib -e WinMainCRTStartup -Wl,--subsystem,windows apps_windows/mensagem.c -luser32 -lkernel32 -o apps_windows/mensagem.exe
x86_64-w64-mingw32-gcc -O2 -ffreestanding -fno-builtin -nostdlib -e WinMainCRTStartup -Wl,--subsystem,windows apps_windows/calcwin.c  -luser32 -lgdi32 -lkernel32 -o apps_windows/calcwin.exe
x86_64-w64-mingw32-gcc -O2 -ffreestanding -fno-builtin -nostdlib -e WinMainCRTStartup -Wl,--subsystem,windows apps_windows/minas.c    -luser32 -lgdi32 -lkernel32 -o apps_windows/minas.exe
x86_64-w64-mingw32-gcc -O2 -ffreestanding -fno-builtin -nostdlib -e WinMainCRTStartup -Wl,--subsystem,windows apps_windows/pongwin.c  -luser32 -lgdi32 -lkernel32 -o apps_windows/pongwin.exe
x86_64-w64-mingw32-gcc -O2 -ffreestanding -fno-builtin -nostdlib -e WinMainCRTStartup -Wl,--subsystem,windows apps_windows/regdemo.c  -ladvapi32 -luser32 -lkernel32 -o apps_windows/regdemo.exe
x86_64-w64-mingw32-gcc -O2 -ffreestanding -fno-builtin -nostdlib -e WinMainCRTStartup -Wl,--subsystem,windows apps_windows/winpaint.c -luser32 -lgdi32 -lkernel32 -o apps_windows/winpaint.exe

fi

echo "=== [2/4] Montando imagem bootavel $VM_ISO (UEFI + Legacy) ==="
rm -rf iso_root
mkdir -p iso_root/boot/limine iso_root/EFI/BOOT

cp target/x86_64-unknown-none/release/yasmin-kernel iso_root/boot/yasmin-kernel
cp boot/limine.conf iso_root/boot/limine/
cp limine/limine-bios.sys limine/limine-bios-cd.bin limine/limine-uefi-cd.bin iso_root/boot/limine/
cp limine/BOOTX64.EFI limine/BOOTIA32.EFI iso_root/EFI/BOOT/

xorriso -as mkisofs \
    -b boot/limine/limine-bios-cd.bin \
    -no-emul-boot -boot-load-size 4 -boot-info-table \
    --efi-boot boot/limine/limine-uefi-cd.bin \
    -efi-boot-part --efi-boot-image --protective-msdos-label \
    iso_root -o "$VM_ISO"

./limine/limine bios-install "$VM_ISO"

if [[ "${YASMIN_FIREFOX:-0}" == 1 && ( -f disk_firefox.img || -f disk_c.img ) ]]; then
    echo "=== [3/4] Usando o disco dedicado do Firefox ESR ==="
else
echo "=== [3/4] Preparando disco SATA com tabela UEFI GPT real (EFI 33MB + C:\\ 64MB + RootFS EXT2 64MB) ==="
# Particao GPT #1: LBA 2048..69631    (33 MB FAT32 YASMIN_EFI em @@1M)
# Particao GPT #2: LBA 71680..202751  (64 MB FAT32 YASMIN_C em @@35M)
# Particao GPT #3: LBA 204800..335871 (64 MB EXT2 LINUX_ROOTFS em @@100M — cabe GTK3 64+ .so!)
EFI_IMG="disk_c.img@@1M"
PART_IMG="disk_c.img@@35M"

NEED_FORMAT=0
if [ ! -f disk_c.img ]; then
    NEED_FORMAT=1
elif [ "$(stat -c%s disk_c.img)" -ne 174063616 ]; then
    echo "[GPT] Atualizando disk_c.img para layout UEFI Boot + RootFS EXT2 64MB (166MB)..."
    rm -f disk_c.img
    NEED_FORMAT=1
fi

if [ "$NEED_FORMAT" = "1" ]; then
    dd if=/dev/zero of=disk_c.img bs=1M count=166 status=none
    /usr/sbin/sgdisk -Z \
        -n 1:2048:69631     -t 1:ef00 -c 1:"EFI_SYSTEM" \
        -n 2:71680:202751   -t 2:0700 -c 2:"YASMIN_OS_C" \
        -n 3:204800:335871  -t 3:8300 -c 3:"LINUX_ROOTFS" \
        disk_c.img >/dev/null
    mformat -i "$EFI_IMG"  -F -c 1 -T 67584 -v YASMIN_EFI ::
    mformat -i "$PART_IMG" -F -T 131072 -v YASMIN_C ::
    mmd -i "$PART_IMG" ::/YASMIN
    mmd -i "$PART_IMG" ::/LINUX
    mmd -i "$PART_IMG" ::/WINDOWS
    mmd -i "$PART_IMG" ::/ETC
    mmd -i "$PART_IMG" ::/USERS
    printf "Bem-vindo ao Yasmin OS Paçoca (Wayland + RootFS EXT2 + Threads POSIX)!\n" > /tmp/leiame.txt
    printf "Yasmin OS Pacoca\nKernel: Hibrido Preemptivo Rust AMD64 + EXT2 RootFS + Wayland\n" > /tmp/versao.txt
    printf "[AERO]\nTEMA=WINDOWS_VISTA\nBLUR=REAL_2PASS\nVFS=ENABLED\nGPT=ENABLED\nEXT2=ENABLED\n" > /tmp/config.ini
    mcopy -i "$PART_IMG" /tmp/leiame.txt ::/LEIAME.TXT
    mcopy -i "$PART_IMG" /tmp/versao.txt ::/VERSAO.TXT
    mcopy -i "$PART_IMG" /tmp/config.ini ::/YASMIN/CONFIG.INI
    rm -f /tmp/leiame.txt /tmp/versao.txt /tmp/config.ini
fi

# Popula/atualiza a Particao #3 EXT2 (RootFS Linux case-sensitive + symlinks + glibc .so OFICIAIS!)
rm -rf /tmp/yasmin_rootfs /tmp/yasmin_rootfs.ext2
mkdir -p /tmp/yasmin_rootfs/etc /tmp/yasmin_rootfs/lib64 /tmp/yasmin_rootfs/lib/x86_64-linux-gnu /tmp/yasmin_rootfs/usr/bin /tmp/yasmin_rootfs/usr/share /tmp/yasmin_rootfs/run/user/0 /tmp/yasmin_rootfs/tmp
printf "NAME=\"Yasmin OS Linux RootFS\"\nVERSION=\"Pe-de-Moleque (EXT2 + Wayland + GTK 3.24)\"\nID=yasmin-linux\n" > /tmp/yasmin_rootfs/etc/os-release
printf "1234567890abcdef1234567890abcdef\n" > /tmp/yasmin_rootfs/etc/machine-id
if [ -d /usr/share/X11/xkb ]; then
    mkdir -p /tmp/yasmin_rootfs/usr/share/X11
    cp -rL /usr/share/X11/xkb /tmp/yasmin_rootfs/usr/share/X11/xkb
fi
printf "Yasmin OS RootFS EXT2 montado com sucesso (case-sensitive + symlinks + libc.so.6)!\nPronto para bibliotecas Linux (.so), GTK3 e Firefox ESR (--wayland).\n" > /tmp/yasmin_rootfs/usr/share/firefox-roadmap.txt
cp -L /lib64/ld-linux-x86-64.so.2 /tmp/yasmin_rootfs/lib64/ld-linux-x86-64.so.2
cp -L /lib/x86_64-linux-gnu/libc.so.6 /tmp/yasmin_rootfs/lib/x86_64-linux-gnu/libc.so.6
cp -L /lib/x86_64-linux-gnu/libm.so.6 /tmp/yasmin_rootfs/lib/x86_64-linux-gnu/libm.so.6
mkdir -p /tmp/yasmin_rootfs/usr/lib/x86_64-linux-gnu
if [ -f /usr/lib/x86_64-linux-gnu/libwayland-client.so.0 ]; then
    cp -L /usr/lib/x86_64-linux-gnu/libwayland-client.so.0 /tmp/yasmin_rootfs/lib/x86_64-linux-gnu/libwayland-client.so.0
    cp -L /usr/lib/x86_64-linux-gnu/libffi.so.8 /tmp/yasmin_rootfs/lib/x86_64-linux-gnu/libffi.so.8
    ln -sf /lib/x86_64-linux-gnu/libwayland-client.so.0 /tmp/yasmin_rootfs/usr/lib/x86_64-linux-gnu/libwayland-client.so.0
    ln -sf /lib/x86_64-linux-gnu/libffi.so.8 /tmp/yasmin_rootfs/usr/lib/x86_64-linux-gnu/libffi.so.8
fi
if [ -f apps_linux/glib_cairo.elf ]; then
    for dep in $(ldd apps_linux/glib_cairo.elf | awk '/=> \//{print $3}'); do
        base=$(basename "$dep")
        if [ ! -f "/tmp/yasmin_rootfs/lib/x86_64-linux-gnu/$base" ]; then
            cp -L "$dep" "/tmp/yasmin_rootfs/lib/x86_64-linux-gnu/$base"
            ln -sf "/lib/x86_64-linux-gnu/$base" "/tmp/yasmin_rootfs/usr/lib/x86_64-linux-gnu/$base"
        fi
    done
fi
if [ -f apps_linux/gtk3_real.elf ]; then
    for dep in $(ldd apps_linux/gtk3_real.elf | awk '/=> \//{print $3}'); do
        base=$(basename "$dep")
        if [ ! -f "/tmp/yasmin_rootfs/lib/x86_64-linux-gnu/$base" ]; then
            cp -L "$dep" "/tmp/yasmin_rootfs/lib/x86_64-linux-gnu/$base"
            ln -sf "/lib/x86_64-linux-gnu/$base" "/tmp/yasmin_rootfs/usr/lib/x86_64-linux-gnu/$base"
        fi
    done
fi
/sbin/mke2fs -q -t ext2 -b 4096 -L LINUX_ROOTFS -d /tmp/yasmin_rootfs /tmp/yasmin_rootfs.ext2 64M
dd if=/tmp/yasmin_rootfs.ext2 of=disk_c.img bs=512 seek=204800 conv=notrunc status=none
rm -rf /tmp/yasmin_rootfs /tmp/yasmin_rootfs.ext2
mmd -D s -i "$PART_IMG" ::/USERS 2>/dev/null || true

mcopy -o -i "$PART_IMG" apps_linux/ola.elf      ::/LINUX/OLA.ELF
mcopy -o -i "$PART_IMG" apps_linux/calc.elf     ::/LINUX/CALC.ELF
mcopy -o -i "$PART_IMG" apps_linux/paint.elf    ::/LINUX/PAINT.ELF
mcopy -o -i "$PART_IMG" apps_linux/monitor.elf  ::/LINUX/MONITOR.ELF
mmd -D s -i "$PART_IMG" ::/WINDOWS/SYSTEM32 2>/dev/null || true
mcopy -o -i "$PART_IMG" apps_linux/notepad.elf  ::/LINUX/NOTEPAD.ELF
mcopy -o -i "$PART_IMG" apps_linux/sysdemo.elf  ::/LINUX/SYSDEMO.ELF
mcopy -o -i "$PART_IMG" apps_linux/browser.elf  ::/LINUX/BROWSER.ELF
mcopy -o -i "$PART_IMG" apps_linux/setup.elf    ::/LINUX/SETUP.ELF
mcopy -o -i "$PART_IMG" apps_linux/snake.elf    ::/LINUX/SNAKE.ELF
mcopy -o -i "$PART_IMG" apps_linux/httpd.elf    ::/LINUX/HTTPD.ELF
mcopy -o -i "$PART_IMG" apps_linux/ftpd.elf     ::/LINUX/FTPD.ELF
mcopy -o -i "$PART_IMG" apps_linux/msn.elf      ::/LINUX/MSN.ELF
mcopy -o -i "$PART_IMG" apps_linux/ray3d.elf    ::/LINUX/RAY3D.ELF
mcopy -o -i "$PART_IMG" apps_linux/chip8.elf    ::/LINUX/CHIP8.ELF
mcopy -o -i "$PART_IMG" apps_linux/piano.elf    ::/LINUX/PIANO.ELF
mcopy -o -i "$PART_IMG" apps_linux/tetris.elf   ::/LINUX/TETRIS.ELF
mcopy -o -i "$PART_IMG" apps_linux/velha.elf    ::/LINUX/VELHA.ELF
mcopy -o -i "$PART_IMG" apps_linux/telnetd.elf  ::/LINUX/TELNETD.ELF
mcopy -o -i "$PART_IMG" apps_linux/space.elf    ::/LINUX/SPACE.ELF
mcopy -o -i "$PART_IMG" apps_linux/synth.elf    ::/LINUX/SYNTH.ELF
mcopy -o -i "$PART_IMG" apps_linux/breakout.elf ::/LINUX/BREAKOUT.ELF
mcopy -o -i "$PART_IMG" apps_linux/wavlab.elf   ::/LINUX/WAVLAB.ELF
mcopy -o -i "$PART_IMG" apps_linux/irc.elf      ::/LINUX/IRC.ELF
mcopy -o -i "$PART_IMG" apps_linux/radio.elf    ::/LINUX/RADIO.ELF
mcopy -o -i "$PART_IMG" apps_linux/chess.elf    ::/LINUX/CHESS.ELF
mcopy -o -i "$PART_IMG" apps_linux/damas.elf    ::/LINUX/DAMAS.ELF
mcopy -o -i "$PART_IMG" apps_linux/memoria.elf  ::/LINUX/MEMORIA.ELF
mcopy -o -i "$PART_IMG" apps_linux/draw.elf     ::/LINUX/DRAW.ELF
mcopy -o -i "$PART_IMG" apps_linux/racing.elf   ::/LINUX/RACING.ELF
mcopy -o -i "$PART_IMG" apps_linux/solitaire.elf ::/LINUX/SOLITAIRE.ELF
mcopy -o -i "$PART_IMG" apps_linux/photoedit.elf ::/LINUX/PHOTOEDIT.ELF
mcopy -o -i "$PART_IMG" apps_linux/fb0demo.elf  ::/LINUX/FB0DEMO.ELF
mcopy -o -i "$PART_IMG" apps_linux/fbdoom.elf   ::/LINUX/FBDOOM.ELF
mcopy -o -i "$PART_IMG" apps_linux/wlclient.elf ::/LINUX/WLCLIENT.ELF
mcopy -o -i "$PART_IMG" apps_linux/posixnet.elf ::/LINUX/POSIXNET.ELF
mcopy -o -i "$PART_IMG" apps_linux/pacocat.elf  ::/LINUX/PACOCAT.ELF
mcopy -o -i "$PART_IMG" apps_linux/yld.so       ::/LINUX/YLD.SO
mcopy -o -i "$PART_IMG" apps_linux/dyntest.elf  ::/LINUX/DYNTEST.ELF
mcopy -o -i "$PART_IMG" apps_linux/dynglibc.elf ::/LINUX/DYNGLIBC.ELF
if [ -f apps_linux/wlreal.elf ]; then
    mcopy -o -i "$PART_IMG" apps_linux/wlreal.elf ::/LINUX/WLREAL.ELF
fi
if [ -f apps_linux/glib_cairo.elf ]; then
    mcopy -o -i "$PART_IMG" apps_linux/glib_cairo.elf ::/LINUX/CAIRO.ELF
fi
if [ -f apps_linux/gtk3_real.elf ]; then
    mcopy -o -i "$PART_IMG" apps_linux/gtk3_real.elf ::/LINUX/GTK3REAL.ELF
fi
printf "REM Script de inicializacao automatica Yasmin OS v6.0\necho [AUTOEXEC] Yasmin OS v6.0 inicializado com sucesso!\n" > /tmp/autoexec.bat
mcopy -o -i "$PART_IMG" /tmp/autoexec.bat       ::/YASMIN/AUTOEXEC.BAT
rm -f /tmp/autoexec.bat
mcopy -o -i "$PART_IMG" apps_linux/linuxreal.elf ::/LINUX/LINUXRL.ELF
mcopy -o -i "$PART_IMG" apps_linux/busybox.elf   ::/LINUX/BUSYBOX.ELF
printf "REM Script de Demonstracao Yasmin OS v3.0\necho === Yasmin OS v3.0 Batch Script ===\ndrives\nhwcheck\n" > /tmp/demo.bat
mcopy -o -i "$PART_IMG" /tmp/demo.bat           ::/YASMIN/DEMO.BAT
printf "REM Programa em Yasmin BASIC\nPRINT \"=== Yasmin BASIC v3.0 ===\"\nLET S = 0\nFOR I = 1 TO 4\nLET S = S + I\nPRINT S\nNEXT\nBEEP 660 50\nPRINT \"Fim do programa BASIC!\"\n" > /tmp/demo.bas
mcopy -o -i "$PART_IMG" /tmp/demo.bas           ::/YASMIN/DEMO.BAS
rm -f /tmp/demo.bat /tmp/demo.bas
mcopy -o -i "$PART_IMG" apps_windows/yasminrt.dll ::/WINDOWS/SYSTEM32/YASMINRT.DLL
mcopy -o -i "$PART_IMG" apps_windows/dlltest.exe  ::/WINDOWS/DLLTEST.EXE
mcopy -o -i "$PART_IMG" apps_linux/ls.elf       ::/LINUX/LS.ELF
mcopy -o -i "$PART_IMG" apps_linux/cat.elf      ::/LINUX/CAT.ELF
mcopy -o -i "$PART_IMG" apps_linux/wc.elf       ::/LINUX/WC.ELF
mcopy -o -i "$PART_IMG" apps_windows/olawin.exe   ::/WINDOWS/OLAWIN.EXE
mcopy -o -i "$PART_IMG" apps_windows/wininfo.exe  ::/WINDOWS/WININFO.EXE
mcopy -o -i "$PART_IMG" apps_windows/winvfs.exe   ::/WINDOWS/WINVFS.EXE
mcopy -o -i "$PART_IMG" apps_windows/mensagem.exe ::/WINDOWS/MENSAGEM.EXE
mcopy -o -i "$PART_IMG" apps_windows/calcwin.exe  ::/WINDOWS/CALCWIN.EXE
mcopy -o -i "$PART_IMG" apps_windows/minas.exe    ::/WINDOWS/MINAS.EXE
mcopy -o -i "$PART_IMG" apps_windows/pongwin.exe  ::/WINDOWS/PONGWIN.EXE
mcopy -o -i "$PART_IMG" apps_windows/regdemo.exe  ::/WINDOWS/REGDEMO.EXE
mcopy -o -i "$PART_IMG" apps_windows/winpaint.exe ::/WINDOWS/WINPAINT.EXE
python3 - << 'PY' 2>/dev/null || true
import math, wave, struct
from PIL import Image, ImageDraw
im = Image.new("RGB", (640, 400), (14, 48, 86))
px = im.load()
for y in range(400):
    for x in range(640):
        px[x, y] = (int(24 + x * 180 / 640), int(48 + y * 130 / 400), int(128 + (640 - x) * 110 / 640))
d = ImageDraw.Draw(im)
d.ellipse([210, 90, 430, 310], fill=(255, 198, 92))
im.save("/tmp/paisagem.bmp")
im.save("/tmp/foto.png")
with wave.open("/tmp/vista.wav", "w") as wf:
    wf.setnchannels(2); wf.setsampwidth(2); wf.setframerate(48000)
    frames = bytearray()
    notes = [523.25, 659.25, 783.99, 987.77]
    for i in range(16000):
        t = i / 48000.0
        env = min(1.0, i / 400.0) * max(0.0, 1.0 - i / 16000.0)
        val = sum(math.sin(2 * math.pi * f * t) for f in notes) * 0.22 * env
        s = int(max(-32000, min(32000, val * 32000)))
        frames += struct.pack("<hh", s, s)
    wf.writeframes(bytes(frames))
PY
[ -f /tmp/paisagem.bmp ] && mcopy -o -i "$PART_IMG" /tmp/paisagem.bmp ::/YASMIN/PAISAGEM.BMP
[ -f /tmp/foto.png ]     && mcopy -o -i "$PART_IMG" /tmp/foto.png     ::/YASMIN/FOTO.PNG
[ -f /tmp/vista.wav ]    && mcopy -o -i "$PART_IMG" /tmp/vista.wav    ::/YASMIN/VISTA.WAV
python3 -c 'import zipfile; z=zipfile.ZipFile("/tmp/pacote.zip","w"); z.writestr("LEIAME_ZIP.TXT","Extraido pelo Yasmin OS v3.2!"); z.writestr("INFO.INI","VERSION=3.2\n"); z.close()' 2>/dev/null || true
[ -f /tmp/pacote.zip ]   && mcopy -o -i "$PART_IMG" /tmp/pacote.zip   ::/YASMIN/PACOTE.ZIP
rm -f /tmp/paisagem.bmp /tmp/foto.png /tmp/vista.wav /tmp/pacote.zip
if mdir -i "$EFI_IMG" ::/BOOT/YASMIN.ELF >/dev/null 2>&1; then
    mcopy -o -i "$EFI_IMG" iso_root/boot/yasmin-kernel ::/BOOT/YASMIN.ELF
    # Atualiza somente a configuração padrão anterior, preservando menus personalizados.
    for config in ::/boot/limine/limine.conf ::/limine.conf; do
        if mtype -i "$EFI_IMG" "$config" | cmp -s - <(sed '1s/timeout: 0/timeout: 2/' boot/installed.conf); then
            mcopy -o -i "$EFI_IMG" boot/installed.conf "$config"
        fi
    done
fi

fi

VM_DISK=disk_c.img
VM_RAM=512M
if [[ "${YASMIN_FIREFOX:-0}" == 1 ]]; then
    [[ -f disk_firefox.img ]] || ./scripts/prepare_firefox_disk.sh
    VM_DISK=disk_firefox.img
    VM_RAM=4G
fi

if [ "${YASMIN_BUILD_ONLY:-0}" = "1" ]; then
    echo "=== [OK] Build Yasmin OS v1.1 concluido ($VM_ISO + $VM_DISK GPT prontos)! ==="
    exit 0
fi

echo "=== [4/4] Iniciando Yasmin OS v1.1 no QEMU (UEFI + SATA GPT + VFS + Relogio Local RTC) ==="
SATA_ARGS="-drive id=disk_c,file=$VM_DISK,if=none,format=raw -device ide-hd,drive=disk_c,bus=ide.0"

NET_ARGS="-netdev user,id=net0,hostfwd=tcp::8080-:80,hostfwd=tcp::2121-:21,hostfwd=tcp::2100-:2100,hostfwd=tcp::2323-:2323,hostfwd=tcp::9000-:9000 -device e1000e,netdev=net0 -device AC97 -device qemu-xhci -device usb-tablet"
if [ -f "/usr/share/OVMF/OVMF_CODE_4M.fd" ] && [ -f "/usr/share/OVMF/OVMF_VARS_4M.fd" ]; then
    [ -f target/OVMF_VARS_4M.fd ] || cp /usr/share/OVMF/OVMF_VARS_4M.fd target/OVMF_VARS_4M.fd
    python3 scripts/wifi_bridge.py qemu-system-x86_64 -M q35 -cpu max -smp 4 -m "$VM_RAM" -boot order=d -rtc base=utc \
        -drive if=pflash,unit=0,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
        -drive if=pflash,unit=1,format=raw,file=target/OVMF_VARS_4M.fd \
        -cdrom "$VM_ISO" $SATA_ARGS $NET_ARGS -serial stdio -no-reboot -no-shutdown
else
    python3 scripts/wifi_bridge.py qemu-system-x86_64 -M q35 -cpu max -smp 4 -m "$VM_RAM" -boot order=d -rtc base=utc -cdrom "$VM_ISO" $SATA_ARGS $NET_ARGS -serial stdio -no-reboot -no-shutdown
fi
