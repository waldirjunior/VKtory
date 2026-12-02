//! Event kinds and call entries shared by the Windows recorder and UNIX readers.

pub const CALL: u8 = 1;
/// A present: the frame number (u64) that ends.
pub const FRAME: u8 = 2;
/// The window starts: frame number (u64), newer-layouts flag (u8).
pub const START: u8 = 3;
/// The window ends: the last frame number (u64).
pub const END: u8 = 4;
/// Object made: entry u16, called-on u64, made u64, u32 count + u64
/// addresses handed out meanwhile, then the arguments.
pub const CREATE: u8 = 5;
/// An object's last reference went: the object (u64).
pub const GONE: u8 = 6;
/// Title memory the GPU layer read: address (u64), bytes. A 20-byte payload
/// is a descriptor slot read (12 bytes of words at the slot address).
pub const MEMORY: u8 = 7;
/// Memory the replay holds as recorded: address u64, length u32, 16-byte
/// BLAKE3 prefix, offset (u64) into `same.bin`.
pub const SAME: u8 = 8;
/// Live only (never in `events.bin`): title memory the PE side saw written (guard faults, the
/// kernel's writes, remappings, DirectStorage): (address u64, length u64) pairs.
pub const WRITTEN: u8 = 9;
/// Live only: the descriptor slot reads of one list call unit in one event, each 20 bytes as in a
/// slot-read `MEMORY` payload (address u64, three words). One event per slot cost a header and a
/// dispatch per read, ~300,000 a frame in the world.
pub const SLOTS: u8 = 10;

pub const MAGIC: &[u8; 8] = b"VICREC02";

macro_rules! entries {
    ($($(#[$attr:meta])* $name:ident = $n:expr),* $(,)?) => {
        /// Entry points a call or creation can name. Append new values without renumbering.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[repr(u16)]
        pub enum Entry { $($(#[$attr])* $name = $n),* }
        impl Entry {
            pub const ALL: &'static [Entry] = &[$(Entry::$name),*];
            pub fn from_u16(n: u16) -> Option<Entry> {
                match n { $($n => Some(Entry::$name),)* _ => None }
            }
        }
    };
}

entries! {
    // Lists.
    ListClose = 1,
    ListReset = 2,
    Draw = 3,
    DrawIndexed = 4,
    Dispatch = 5,
    CopyBufferRegion = 6,
    CopyTextureRegion = 7,
    CopyResource = 8,
    Resolve = 9,
    Topology = 10,
    Viewports = 11,
    Scissors = 12,
    BlendFactor = 13,
    StencilRef = 14,
    SetPipeline = 15,
    Barrier = 16,
    Heaps = 17,
    ComputeTable = 18,
    GraphicsTable = 19,
    ComputeConstant = 20,
    GraphicsConstant = 21,
    ComputeConstants = 22,
    GraphicsConstants = 23,
    ComputeView = 24,
    GraphicsView = 25,
    IndexBuffer = 26,
    VertexBuffers = 27,
    Targets = 28,
    ClearDsv = 29,
    ClearRtv = 30,
    ExecuteIndirect = 31,
    CopyMemory = 32,
    DepthBounds = 33,
    Write32 = 34,
    Write64 = 35,
    WaitValue = 36,
    WaitValue64 = 37,
    CopyTextureRegionX = 38,
    CopyResourceX = 39,
    DispatchMesh = 40,
    QueryMark = 41,
    ResolveQueries = 42,
    DispatchX = 43,
    DispatchMeshX = 44,
    Sync = 45,
    ListResetX = 46,
    BarrierGroups = 47,
    AllocateUpload = 48,
    /// `BarrierGroups` with the groups and their barriers as memory
    /// (`barrier_groups`); `BarrierGroups` recordings hold the pointer only.
    BarrierGroupsFull = 49,
    // Queues.
    Execute = 100,
    Signal = 101,
    Wait = 102,
    Present = 103,
    CopyPageMappings = 104,
    /// `CopyPageMappings` with each batch's ranges after the arguments
    /// (count, batches, pool, pool pages, flags, then each batch's ranges
    /// as memory); `CopyPageMappings` recordings lack the ranges.
    CopyPageMappingsRanges = 105,
    // Creations (CREATE events, recorded from the start).
    CreateQueue = 200,
    CreateQueueX = 201,
    CreateAllocator = 202,
    CreateList = 203,
    CreateListX = 204,
    CreateFence = 205,
    CreateQueryHeap = 206,
    CreateSignature = 207,
    CreateRoot = 208,
    CreateDescriptorHeap = 209,
    CreateHeap = 210,
    CreateCommitted = 211,
    CreateCommitted3 = 212,
    CreatePlaced = 213,
    CreateAtAddress = 214,
    RegisterPagePool = 215,
    CreatePipeline = 216,
    // Device calls inside the window (CALL events).
    CreateCbv = 300,
    CreateSrv = 301,
    CreateUav = 302,
    CreateRtv = 303,
    CreateDsv = 304,
    CreateSampler = 305,
    CreateSamplerX = 306,
    CreatePlacedSrv = 307,
    CreatePlacedUav = 308,
    CopyDescriptorsSimple = 309,
    CopyDescriptors = 310,
    FenceSignal = 311,
    UnregisterPagePool = 312,
    // The view table's changes, live only.
    /// A new or reused entry: number (u32), generation (u32), the view as memory
    /// (`descriptor::views_bytes` encoding of one view).
    ViewEntry = 313,
    /// A new shape of placed views: number (u32), the shape as memory (u8, 28 words).
    ViewShape = 314,
    /// An entry freed with its resource: number (u32), new generation (u32).
    ViewForget = 315,
    /// Live: whether a pipeline is a stage of the ray-tracing structure builder, as
    /// `pipeline::of_builder` decided at its creation, and what it does with title memory by address
    /// (`pipeline::memory_use`): pipeline (u64), flags (u32: 1 builder, 2 stores by address), root
    /// UAV slots (u64, a bit per root parameter).
    PipelineBuilder = 316,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_numbers_round_trip_without_accepting_reserved_values() {
        for &entry in Entry::ALL {
            assert_eq!(Entry::from_u16(entry as u16), Some(entry));
        }
        assert_eq!(Entry::from_u16(0), None);
        assert_eq!(Entry::from_u16(99), None);
        assert_eq!(Entry::from_u16(u16::MAX), None);
    }
}
