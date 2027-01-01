#![no_std]
pub const ABI_VERSION:u16=1;
pub const COMM_LEN:usize=16;
#[repr(C)]
#[derive(Clone,Copy,Debug)]
pub struct ProcessExecEvent{pub abi_version:u16,pub kind:u8,pub reserved:u8,pub pid:u32,pub uid:u32,pub gid:u32,pub timestamp_ns:u64,pub comm:[u8;COMM_LEN]}
impl ProcessExecEvent{pub const fn new()->Self{Self{abi_version:ABI_VERSION,kind:1,reserved:0,pid:0,uid:0,gid:0,timestamp_ns:0,comm:[0;COMM_LEN]}}}
