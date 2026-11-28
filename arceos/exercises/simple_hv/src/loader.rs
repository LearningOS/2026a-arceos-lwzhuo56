use std::fs::File;
use std::io::{self, Read};

use axhal::mem::PAGE_SIZE_4K;
use axhal::paging::MappingFlags;
use axmm::AddrSpace;

use crate::VM_ENTRY;

pub fn load_vm_image(fname: &str, uspace: &mut AddrSpace) -> io::Result<()> {
    ax_println!("app: {}", fname);
    let mut file = File::open(fname)?;
    let mut buf = alloc::vec::Vec::new();
    file.read_to_end(&mut buf)?;
    assert!(
        !buf.is_empty() && buf.len() <= PAGE_SIZE_4K,
        "Guest image must fit in one nonempty page"
    );
    uspace
        .map_alloc(
            VM_ENTRY.into(),
            PAGE_SIZE_4K,
            MappingFlags::READ | MappingFlags::WRITE | MappingFlags::EXECUTE | MappingFlags::USER,
            true,
        )
        .unwrap();
    uspace.write(VM_ENTRY.into(), &buf).unwrap();
    Ok(())
}
