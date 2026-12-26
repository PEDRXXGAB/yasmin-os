# Configuração Central dos Scripts

Os scripts Bash compartilham os defaults em `scripts/project.env`:

- `YASMIN_ISO`: ISO padrão de build;
- `YASMIN_FULL_ISO`: ISO all-in-one;
- `YASMIN_DISK`: imagem de disco FAT32/GPT;
- `YASMIN_QEMU_RAM`: memória padrão da VM;
- `YASMIN_QEMU_CPUS`: CPUs padrão da VM;
- `YASMIN_FIREFOX`: habilita o fluxo com Firefox;
- `YASMIN_BUILD_ONLY`: controla o modo de construção do script principal.

As variáveis de ambiente continuam aceitando sobrescrita antes da execução. Para Linux/WSL:

```bash
YASMIN_QEMU_RAM=6G YASMIN_QEMU_CPUS=2 bash scripts/boot.sh yasmin-os.iso disk_c.img
YASMIN_FIREFOX=1 bash scripts/run.sh
```

No CI, `YASMIN_DISK`, `YASMIN_ISO` e `YASMIN_CI_WORKDIR` configuram o teste integrado de QEMU.
