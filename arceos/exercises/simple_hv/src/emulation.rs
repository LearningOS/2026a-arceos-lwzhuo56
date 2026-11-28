use crate::regs::{GeneralPurposeRegisters, GprIndex};

const VIRTUAL_HART_ID: usize = 0x1234;
const MMIO_REGISTER_ADDR: usize = 64;
const MMIO_REGISTER_VALUE: usize = 0x6688;

/// Emulate `csrr rd, mhartid` (CSRRS with rs1=x0).
pub fn emulate_mhartid(instruction: u32, regs: &mut GeneralPurposeRegisters) -> bool {
    if instruction & !0xf80 != 0xf140_2073 {
        return false;
    }
    let rd = GprIndex::from_raw((instruction >> 7) & 0x1f).unwrap();
    regs.set_reg(rd, VIRTUAL_HART_ID);
    true
}

/// Emulate an RV64 LD from the virtual device's single 64-bit register.
pub fn emulate_mmio_load(
    instruction: u32,
    fault_addr: usize,
    regs: &mut GeneralPurposeRegisters,
) -> bool {
    if instruction & 0x707f != 0x3003 || fault_addr != MMIO_REGISTER_ADDR {
        return false;
    }
    let rs1 = GprIndex::from_raw((instruction >> 15) & 0x1f).unwrap();
    let offset = (instruction as i32 >> 20) as isize;
    if regs.reg(rs1).wrapping_add(offset as usize) != fault_addr {
        return false;
    }
    let rd = GprIndex::from_raw((instruction >> 7) & 0x1f).unwrap();
    regs.set_reg(rd, MMIO_REGISTER_VALUE);
    true
}
