use spin::Lazy;
use x86_64::VirtAddr;
use x86_64::instructions::segmentation::{CS, DS, ES, SS, Segment};
use x86_64::instructions::tables::load_tss;
use x86_64::structures::gdt::{Descriptor, GlobalDescriptorTable, SegmentSelector};
use x86_64::structures::tss::TaskStateSegment;

pub const DOUBLE_FAULT_IST_INDEX: u16 = 0;

#[repr(C, align(16))]
struct AlignedStack([u8; 4096 * 5]);

static mut DOUBLE_FAULT_STACK: AlignedStack = AlignedStack([0; 4096 * 5]);
static mut KERNEL_PRIV_STACK: AlignedStack = AlignedStack([0; 4096 * 5]);

static TSS: Lazy<TaskStateSegment> = Lazy::new(|| {
    let mut tss = TaskStateSegment::new();
    // Pilha de Ring 0 usada automaticamente pela CPU quando uma IRQ dispara em Ring 3!
    tss.privilege_stack_table[0] = {
        let start = VirtAddr::from_ptr(&raw const KERNEL_PRIV_STACK);
        start + (4096 * 5) as u64
    };
    tss.interrupt_stack_table[DOUBLE_FAULT_IST_INDEX as usize] = {
        let start = VirtAddr::from_ptr(&raw const DOUBLE_FAULT_STACK);
        start + (4096 * 5) as u64
    };
    tss
});

#[derive(Clone, Copy)]
pub struct Selectors {
    pub kernel_code: SegmentSelector,
    pub kernel_data: SegmentSelector,
    pub user_data: SegmentSelector,
    pub user_code: SegmentSelector,
    pub tss: SegmentSelector,
}

static GDT: Lazy<(GlobalDescriptorTable, Selectors)> = Lazy::new(|| {
    let mut gdt = GlobalDescriptorTable::new();
    // ORDEM EXATA exigida pelo MSR STAR do AMD64 SYSCALL/SYSRET:
    // 0x08: Kernel Code | 0x10: Kernel Data | 0x1B: User Data | 0x23: User Code
    let kernel_code = gdt.append(Descriptor::kernel_code_segment());
    let kernel_data = gdt.append(Descriptor::kernel_data_segment());
    let user_data = gdt.append(Descriptor::user_data_segment());
    let user_code = gdt.append(Descriptor::user_code_segment());
    let tss = gdt.append(Descriptor::tss_segment(&TSS));
    (
        gdt,
        Selectors {
            kernel_code,
            kernel_data,
            user_data,
            user_code,
            tss,
        },
    )
});

pub fn init() {
    GDT.0.load();
    unsafe {
        CS::set_reg(GDT.1.kernel_code);
        SS::set_reg(GDT.1.kernel_data);
        DS::set_reg(GDT.1.kernel_data);
        ES::set_reg(GDT.1.kernel_data);
        load_tss(GDT.1.tss);
    }
}

pub fn selectors() -> Selectors {
    GDT.1
}
