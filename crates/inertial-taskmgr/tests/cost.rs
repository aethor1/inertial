#![cfg(windows)]

use inertial_taskmgr::Sampler;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Mutex;
use std::time::Instant;
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessHandleCount, GetProcessTimes,
};

struct CountingAllocator;

thread_local! {
    static ALLOCATIONS: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}

fn allocated(bytes: usize) {
    ALLOCATIONS.with(|count| {
        if let Some((allocations, total)) = count.get() {
            count.set(Some((allocations + 1, total + bytes)));
        }
    });
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        allocated(layout.size());
        System.alloc(layout)
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        allocated(layout.size());
        System.alloc_zeroed(layout)
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        allocated(size);
        System.realloc(ptr, layout, size)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout);
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;
static SAMPLING: Mutex<()> = Mutex::new(());

fn pids() -> Vec<u32> {
    (1..=40)
        .map(|offset| u32::MAX - offset)
        .chain(Some(std::process::id()))
        .collect()
}

fn cpu_ticks() -> u64 {
    let (mut created, mut exited, mut kernel, mut user) = Default::default();
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
        .unwrap();
    }
    ((kernel.dwHighDateTime as u64) << 32 | kernel.dwLowDateTime as u64)
        + ((user.dwHighDateTime as u64) << 32 | user.dwLowDateTime as u64)
}

fn handles() -> u32 {
    let mut count = 0;
    unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut count) }.unwrap();
    count
}

#[test]
fn hundred_samples_average_under_five_ms_cpu() {
    let _guard = SAMPLING.lock().unwrap();
    let pids = pids();
    let mut sampler = Sampler::new();
    for _ in 0..3 {
        sampler.sample(&pids);
    }
    let start = Instant::now();
    let cpu = cpu_ticks();
    ALLOCATIONS.with(|count| count.set(Some((0, 0))));
    for _ in 0..100 {
        std::hint::black_box(sampler.sample(&pids));
    }
    let (allocations, bytes) = ALLOCATIONS.with(|count| count.replace(None).unwrap());
    let cpu_ms = (cpu_ticks() - cpu) as f64 / 10_000.0 / 100.0;
    eprintln!(
        "sample: {cpu_ms:.4} ms CPU, {:.4} ms wall, {:.2} Rust allocations, {:.2} bytes allocated (41 PIDs, 100 samples)",
        start.elapsed().as_secs_f64() * 10.0,
        allocations as f64 / 100.0,
        bytes as f64 / 100.0,
    );
    assert!(cpu_ms < 5.0, "average sample CPU: {cpu_ms:.4} ms");
    assert_eq!(allocations, 100, "only the returned Vec should allocate");
}

#[test]
fn handles_do_not_grow_across_samples_or_sampler_drops() {
    let _guard = SAMPLING.lock().unwrap();
    let pids = pids();
    {
        let mut sampler = Sampler::new();
        for _ in 0..3 {
            sampler.sample(&pids);
        }
    }
    let baseline = handles();
    for _ in 0..3 {
        let mut sampler = Sampler::new();
        sampler.sample(&pids);
        let before = handles();
        for _ in 0..100 {
            sampler.sample(&pids);
        }
        assert!(handles() <= before);
        drop(sampler);
        assert!(handles() <= baseline);
    }
}
