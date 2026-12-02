// Shared by vkback-unix and the PE loader (`victory_gpu::unixgate`): call codes and the argument
// block. Every unix call takes a pointer to one `Call`: six inputs, six outputs, a return value
// (0 = ok, 1 = "nothing to do" where noted, negative = error; see OP_LAST_ERROR).

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Call {
    pub a: [u64; 6],
    pub o: [u64; 6],
    pub ret: i64,
}

// ---- umem ----

/// a1 = vram_limit (0 = none), a2 = chunk_size (0 = default). o0 = device bias (0 until the first
/// window is made), o1 = 1 if capture/replay.
pub const OP_INIT: u32 = 0;
/// a0 = Xbox attributes, a1 = addr, a2 = len, a3 = prot (0 none, 1 r, 2 rw); ret 1 = CPU-only
/// attributes (nothing allocated). o0 = block id, o1 = kind placed, o2 = device address,
/// o3 = VkBuffer, o4 = VkDeviceMemory, o5 = buffer offset.
pub const OP_COMMIT_ATTR: u32 = 1;
/// a0 = at, a1 = len. a2 bit 0: unview nothing, only tell umem's timeline (`UMEM_TIMELINE`) that a
/// remap of the PE side failed and left `[at, at + len)` unmapped (xmem.rs, memtimeline).
pub const OP_UNVIEW: u32 = 2;
/// a0 = block.
pub const OP_DECOMMIT: u32 = 3;
/// a0 = kind, a1 = size, a2 = chunk size. o0 = pool.
pub const OP_POOL_CREATE: u32 = 4;
/// a0 = pool, a1 = offset, a2 = len, a3 = at, a4 = kind for the chunks this view backs (0: the
/// pool's, else kind + 1). a5 bit 0: `at` is the caller's own window over the pool, never a title
/// address (umem `host_range`); a5 [`POOL_VIEW_GPU_ONLY`]: bound for the GPU only, nothing mapped
/// for the CPU (umem `pool_view_gpu_only`).
pub const OP_POOL_VIEW: u32 = 5;
/// `OP_POOL_VIEW` a5 bit: a view in one of the title's GPU-only view spaces (console protection 0x800).
pub const POOL_VIEW_GPU_ONLY: u64 = 2;
/// a0 = pool, a1 = offset, a2 = len.
pub const OP_POOL_RELEASE: u32 = 6;
/// a0 = pool, a1 = offset; ret = kind of the backing chunk, or -1 (not backed yet).
pub const OP_POOL_KIND: u32 = 7;
/// o0 = spills, o1 = chunks created, o2 = chunks freed, o3 = device bias (known after the first commit).
pub const OP_STATS: u32 = 8;
/// a0 = kind. o0 = heap budget, o1 = heap usage, o2 = held, o3 = used.
pub const OP_BUDGET: u32 = 9;
/// a0 = address, a1 = length: ret = 1 if part of it is VRAM or write-combined GTT (a CPU read
/// there runs at 0.02-0.16 GB/s), 0 otherwise. The PE side's checked entry point for its reads.
pub const OP_CPU_READ_SLOW: u32 = 10;
/// a0 = pointer to a buffer, a1 = capacity; ret = bytes written (the last error text of this process).
pub const OP_LAST_ERROR: u32 = 11;

// ---- vkback live ----

/// a0 = pointer to a batch of events (events.bin layout without the magic), a1 = bytes. Copied and
/// queued for the renderer thread. o0 = bytes queued after it.
pub const OP_LIVE_EVENTS: u32 = 12;
/// o0 = bytes queued, o1 = batches handled, o2 = 1 if the renderer stopped (panic), o3 = draws,
/// o4 = renderer busy us, o5 = GPU busy us (low 40 bits) | (dispatches << 40).
pub const OP_LIVE_STATS: u32 = 13;
/// a0 = pointer to u64[2 * a1] (fence, value) pairs the GPU has reached; waits up to a2 ms for
/// one. ret = pairs written, or `DONE_RENDERER_STOPPED`. A pair whose first word is one of the
/// `DONE_*` tags is no fence: work the PE side does at that point, in order, before the fences
/// after it. With a1 = 0, returns counters in o0..=o4.
pub const OP_LIVE_DONE: u32 = 14;
/// `OP_LIVE_DONE` return value when the renderer can no longer reach fences.
pub const DONE_RENDERER_STOPPED: i64 = -2;
/// `OP_LIVE_DONE` tag: write the GPU clock (the D3D12 path's) at the address in the second word.
pub const DONE_STAMP_GPU: u64 = u64::MAX;
/// `OP_LIVE_DONE` tag: write the system clock at the address in the second word.
pub const DONE_STAMP_SYSTEM: u64 = u64::MAX - 1;
/// a0 = pointer to u64[2 * a1] (title address, length) ranges the PE side is to guard for texture
/// writes (length bit 63: stop guarding); ret = pairs written.
pub const OP_LIVE_GUARDS: u32 = 15;
/// The title's window. a0 = its X window (winex11's `__wine_x11_whole_window` property), a1 = the
/// HWND, a2/a3 = client width/height (for the log).
pub const OP_LIVE_WINDOW: u32 = 16;
/// Page mappings in queue order (vkback maporder.rs): a0 = the `CopyPageMappingsBatchX` call's
/// event sequence number, a1 = pointer to u64[2 * a2] destination (address, length) ranges,
/// a3 = what: `REMAP_DEFERRED` (registered; mapped once released, ret 1 = refused, map now),
/// `REMAP_APPLYING` (it is about to be mapped; a1/a2 unused).
pub const OP_LIVE_REMAP: u32 = 17;
pub const REMAP_DEFERRED: u64 = 0;
pub const REMAP_APPLYING: u64 = 2;
/// The PE remapper's wait (vkback maporder.rs `take_released`): a3 = every number up to it is
/// mapped (0: none yet); a0 = pointer to u64[a1] for released numbers, waits up to a2 ms for one.
/// ret = numbers written.
pub const OP_LIVE_REMAPS: u32 = 18;
/// A hotkey went down. a0 = its Windows virtual-key code (the PE side's input poll thread sends
/// F1-F12 only); vkback hotkey.rs maps keys to actions. ret 0.
pub const OP_LIVE_HOTKEY: u32 = 19;
/// The PE side's note of one title present for the frame flight recorder (vkback frec.rs).
/// a0 = present number (counted as the renderer counts them), a1 = us since the title's previous
/// Present, a2 = heap-sync us (all threads), a3 = DirectStorage requests, a4 = DirectStorage KiB,
/// a5 = fresh PE shader translations. ret 0; never waits.
pub const OP_LIVE_FRAME: u32 = 20;

/// Entries of `vkback-unix`'s call table (`__wine_unix_call_funcs`), derived from the last code.
pub const OP_COUNT: usize = OP_LIVE_FRAME as usize + 1;
