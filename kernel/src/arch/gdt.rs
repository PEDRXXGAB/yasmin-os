use core::cell::UnsafeCell;
use spin::Once;
use x86_64::VirtAddr;
use x86_64::instructions::segmentation::{CS, DS, ES, SS, Segment};
use x86_64::instructions::tables::load_tss;
use x86_64::structures::gdt::{Descriptor, GlobalDescriptorTable, SegmentSelector};
use x86_64::structures::tss::TaskStateSegment;

pub const DOUBLE_FAULT_IST_INDEX: u16 = 0;

#[repr(C, align(16))]
struct AlignedStack(UnsafeCell<[u8; 4096 * 5]>);
unsafe impl Sync for AlignedStack {}

static DOUBLE_FAULT_STACK: AlignedStack = AlignedStack(UnsafeCell::new([0; 4096 * 5]));
static KERNEL_PRIV_STACK: AlignedStack = AlignedStack(UnsafeCell::new([0; 4096 * 5]));

static mut TSS: TaskStateSegment = TaskStateSegment::new();
static GDT_STORAGE: Once<(GlobalDescriptorTable, Selectors)> = Once::new();

#[derive(Clone, Copy)]
pub struct Selectors {
    pub kernel_code: SegmentSelector,
    pub kernel_data: SegmentSelector,
    pub user_data: SegmentSelector,
    pub user_code: SegmentSelector,
    pub tss: SegmentSelector,
}

pub fn default_rsp0() -> u64 {
    let start = VirtAddr::from_ptr(KERNEL_PRIV_STACK.0.get());
    (start + (4096 * 5) as u64).as_u64()
}

pub fn init() {
    unsafe {
        let tss = &mut *(&raw mut TSS);
        tss.privilege_stack_table[0] = VirtAddr::new(default_rsp0());
        tss.interrupt_stack_table[DOUBLE_FAULT_IST_INDEX as usize] = {
            let start = VirtAddr::from_ptr(DOUBLE_FAULT_STACK.0.get());
            start + (4096 * 5) as u64
        };

        let mut gdt = GlobalDescriptorTable::new();
        // ORDEM EXATA exigida pelo MSR STAR do AMD64 SYSCALL/SYSRET:
        // 0x08: Kernel Code | 0x10: Kernel Data | 0x1B: User Data | 0x23: User Code
        let kernel_code = gdt.append(Descriptor::kernel_code_segment());
        let kernel_data = gdt.append(Descriptor::kernel_data_segment());
        let user_data = gdt.append(Descriptor::user_data_segment());
        let user_code = gdt.append(Descriptor::user_code_segment());
        let tss_sel = gdt.append(Descriptor::tss_segment(&*(&raw const TSS)));

        let sel = Selectors {
            kernel_code,
            kernel_data,
            user_data,
            user_code,
            tss: tss_sel,
        };
        let stored = GDT_STORAGE.call_once(|| (gdt, sel));
        stored.0.load();

        CS::set_reg(stored.1.kernel_code);
        SS::set_reg(stored.1.kernel_data);
        DS::set_reg(stored.1.kernel_data);
        ES::set_reg(stored.1.kernel_data);
        load_tss(stored.1.tss);
    }
}

/// Atualiza o RSP0 do TSS a cada troca de contexto para que interrupcoes em Ring 3
/// caiam sempre na pilha de kernel exclusiva do processo em execucao!
#[inline]
pub fn set_tss_rsp0(rsp0: u64) {
    unsafe {
        (&mut *(&raw mut TSS)).privilege_stack_table[0] = VirtAddr::new(rsp0);
    }
}

pub fn selectors() -> Selectors {
    GDT_STORAGE.get().expect("GDT nao inicializada").1
}
