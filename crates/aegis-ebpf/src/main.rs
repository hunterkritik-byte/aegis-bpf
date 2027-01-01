#![no_std]
#![no_main]

use aya_ebpf::{
    helpers::{
        bpf_get_current_comm, bpf_get_current_pid_tgid, bpf_get_current_uid_gid,
        bpf_ktime_get_ns,
    },
    macros::{map, tracepoint},
    maps::RingBuf,
    programs::TracePointContext,
};
use aegis_common::{ProcessExecEvent, COMM_LEN};

#[map]
static EVENTS: RingBuf = RingBuf::with_byte_size(4096, 0);

#[tracepoint]
pub fn aegis_sched_process_exec(_ctx: TracePointContext) -> u32 {
    let ids = unsafe { bpf_get_current_pid_tgid() };
    let credentials = unsafe { bpf_get_current_uid_gid() };
    let comm = unsafe { bpf_get_current_comm() }.unwrap_or([0; COMM_LEN]);

    let mut event = ProcessExecEvent::new();
    event.pid = (ids >> 32) as u32;
    event.uid = credentials as u32;
    event.gid = (credentials >> 32) as u32;
    event.timestamp_ns = unsafe { bpf_ktime_get_ns() };
    event.comm = comm;

    if let Some(mut slot) = EVENTS.reserve::<ProcessExecEvent>(0) {
        slot.write(event);
        slot.submit(0);
    }
    0
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    unsafe { core::hint::unreachable_unchecked() }
}
