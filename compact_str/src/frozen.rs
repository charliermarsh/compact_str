//! An immutable, cheaply cloned compact string.
//!
//! [`FrozenCompactString`] is intentionally a separate type from [`CompactString`]. Its smaller
//! inline capacity and atomic reference counting are useful for immutable compiler data, but would
//! be poor tradeoffs for mutation-heavy workloads.

use alloc::string::String;
use alloc::sync::Arc;
use core::borrow::Borrow;
use core::cmp::Ordering;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::ops::Deref;
use core::{mem, ptr, slice, str};

use crate::repr::LastByte;
use crate::CompactString;

/// The number of UTF-8 bytes stored directly inside a [`FrozenCompactString`].
pub const FROZEN_INLINE_CAPACITY: usize = 15;

const INLINE_TAG_BASE: u8 = LastByte::L0 as u8;
const HEAP_TAG_MAX: u8 = LastByte::V127 as u8;
const REPR_SIZE: usize = 16;
const TAIL_SIZE: usize = REPR_SIZE - mem::size_of::<*const ()>() - 1;

/// A 16-byte immutable string with 15 bytes of inline storage and shared heap allocations.
///
/// Values of up to [`FROZEN_INLINE_CAPACITY`] bytes are stored in the value itself. Longer values
/// use an atomically reference-counted allocation, making clones independent of the string length.
/// This type is most useful for immutable, clone-heavy data such as compiler symbols. For mutable
/// strings, or workloads where heap strings are rarely cloned, [`CompactString`] generally avoids
/// the reference-counting overhead and offers a larger inline capacity.
///
/// Heap construction copies the bytes into an `Arc` allocation, even when the input is an owned
/// [`String`]. Unlike `CompactString::from(String)`, it cannot reuse a `String` allocation because
/// the reference count must share an allocation with the bytes. Heap clone and drop also perform
/// atomic reference-count operations.
///
/// `FrozenCompactString` and `Option<FrozenCompactString>` are both 16 bytes on supported targets.
/// The type is only available on targets with pointer-width atomic operations
/// (`target_has_atomic = "ptr"`), as required by its shared [`Arc`] storage.
#[repr(transparent)]
pub struct FrozenCompactString(FrozenRepr);

/// The representation is laid out as a pointer-sized field, a byte tail, and a niche-bearing final
/// byte. Inline values reinterpret the first 15 bytes as string storage and use the final byte for
/// their length. Heap values retain the data pointer returned by `Arc<[u8]>::into_raw`; the tail and
/// final byte encode the slice length.
///
/// A Rust slice cannot exceed `isize::MAX` bytes, so the most significant length byte is at most
/// 127. Inline length markers occupy 192 through 207. The unused [`LastByte`] discriminants provide
/// the niche that keeps `Option<FrozenCompactString>` at 16 bytes.
#[repr(C)]
struct FrozenRepr(*const (), [u8; TAIL_SIZE], LastByte);

#[cfg(target_pointer_width = "64")]
#[repr(C, align(8))]
struct FrozenInline([u8; FROZEN_INLINE_CAPACITY], LastByte);

#[cfg(target_pointer_width = "32")]
#[repr(C, align(4))]
struct FrozenInline([u8; FROZEN_INLINE_CAPACITY], LastByte);

#[cfg(not(any(target_pointer_width = "32", target_pointer_width = "64")))]
compile_error!("FrozenCompactString only supports 32-bit and 64-bit targets");

static_assertions::assert_eq_size!(FrozenRepr, FrozenInline, [u8; REPR_SIZE]);
static_assertions::assert_eq_align!(FrozenRepr, FrozenInline);
static_assertions::assert_eq_size!(
    FrozenCompactString,
    Option<FrozenCompactString>,
    [u8; REPR_SIZE]
);

impl FrozenCompactString {
    /// Creates a compact immutable string.
    #[inline]
    pub fn new(text: impl AsRef<str>) -> Self {
        Self(FrozenRepr::new(text.as_ref()))
    }

    /// Returns the string as a `str` slice.
    #[inline]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    /// Returns the string's length in UTF-8 bytes.
    #[inline]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Returns `true` if the string has a length of zero.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Returns `true` if the string uses shared heap storage.
    #[inline]
    pub fn is_heap_allocated(&self) -> bool {
        self.0.is_heap_allocated()
    }
}

impl FrozenRepr {
    #[inline]
    fn new(text: &str) -> Self {
        if text.len() <= FROZEN_INLINE_CAPACITY {
            Self::new_inline(text)
        } else {
            Self::new_heap(text)
        }
    }

    #[inline]
    fn new_inline(text: &str) -> Self {
        let mut inline = FrozenInline(
            [0; FROZEN_INLINE_CAPACITY],
            last_byte(INLINE_TAG_BASE + text.len() as u8),
        );
        inline.0[..text.len()].copy_from_slice(text.as_bytes());

        // SAFETY: `FrozenInline` and `FrozenRepr` have identical size and alignment. The final
        // byte is a valid `LastByte`, and raw pointers permit any bit pattern for the inline case.
        unsafe { mem::transmute(inline) }
    }

    #[cold]
    fn new_heap(text: &str) -> Self {
        let raw = Arc::<[u8]>::into_raw(Arc::from(text.as_bytes()));
        let len_bytes = text.len().to_le_bytes();
        let high_byte_index = len_bytes.len() - 1;
        let mut tail = [0; TAIL_SIZE];
        tail[..high_byte_index].copy_from_slice(&len_bytes[..high_byte_index]);

        // Rust requires slice allocations to be no larger than `isize::MAX`, making the high byte
        // a valid `LastByte` in the range 0..=127.
        debug_assert!(len_bytes[high_byte_index] <= HEAP_TAG_MAX);
        Self(
            raw.cast::<u8>().cast::<()>(),
            tail,
            last_byte(len_bytes[high_byte_index]),
        )
    }

    #[inline(always)]
    fn last_byte(&self) -> u8 {
        self.2 as u8
    }

    #[inline(always)]
    fn is_heap_allocated(&self) -> bool {
        self.last_byte() <= HEAP_TAG_MAX
    }

    #[inline]
    fn len(&self) -> usize {
        if self.is_heap_allocated() {
            self.heap_len()
        } else {
            self.last_byte() as usize - INLINE_TAG_BASE as usize
        }
    }

    #[inline]
    fn heap_len(&self) -> usize {
        debug_assert!(self.is_heap_allocated());

        let mut bytes = 0usize.to_le_bytes();
        let high_byte_index = bytes.len() - 1;
        bytes[..high_byte_index].copy_from_slice(&self.1[..high_byte_index]);
        bytes[high_byte_index] = self.last_byte();
        usize::from_le_bytes(bytes)
    }

    #[inline]
    fn as_str(&self) -> &str {
        let bytes = if self.is_heap_allocated() {
            // SAFETY: The pointer and encoded length came from an `Arc<[u8]>` that this value owns
            // one strong reference to, and the allocation remains immutable for its lifetime.
            unsafe { &*self.raw_arc_ptr() }
        } else {
            let len = self.last_byte() as usize - INLINE_TAG_BASE as usize;
            // SAFETY: Inline bytes begin at the same address as the representation, and `len` is
            // in 0..=15 by construction.
            unsafe { slice::from_raw_parts(ptr::from_ref(self).cast::<u8>(), len) }
        };

        // SAFETY: Both representations are created exclusively from valid `str` values and expose
        // no mutation that could violate UTF-8.
        unsafe { str::from_utf8_unchecked(bytes) }
    }

    #[inline]
    fn raw_arc_ptr(&self) -> *const [u8] {
        debug_assert!(self.is_heap_allocated());
        ptr::slice_from_raw_parts(self.0.cast::<u8>(), self.heap_len())
    }
}

/// Converts a byte known to be in one of `LastByte`'s inhabited ranges.
#[inline(always)]
fn last_byte(byte: u8) -> LastByte {
    debug_assert!(byte <= HEAP_TAG_MAX || (INLINE_TAG_BASE..=INLINE_TAG_BASE + 15).contains(&byte));

    // SAFETY: `LastByte` contains variants 0..=217. Callers only pass 0..=127 or 192..=207.
    unsafe { mem::transmute(byte) }
}

impl Clone for FrozenRepr {
    #[inline]
    fn clone(&self) -> Self {
        if self.is_heap_allocated() {
            // SAFETY: `raw_arc_ptr` reconstructs the pointer returned by `Arc::into_raw`, and this
            // value owns a live strong reference for the duration of this call.
            unsafe { Arc::increment_strong_count(self.raw_arc_ptr()) };
        }

        // SAFETY: Inline values have no resources. For heap values we incremented the strong count,
        // so copying the representation transfers ownership of that new strong reference.
        unsafe { ptr::read(self) }
    }
}

impl Drop for FrozenRepr {
    #[inline]
    fn drop(&mut self) {
        if self.is_heap_allocated() {
            // SAFETY: Each heap representation owns exactly one strong reference corresponding to
            // this raw pointer. Reconstructing and dropping the Arc releases that reference.
            unsafe { drop(Arc::from_raw(self.raw_arc_ptr())) };
        }
    }
}

// SAFETY: Inline values contain owned bytes. Heap values hold a strong reference to an immutable
// `Arc<[u8]>`, which is Send and Sync.
unsafe impl Send for FrozenRepr {}
// SAFETY: See the `Send` implementation above; no API exposes mutation of shared storage.
unsafe impl Sync for FrozenRepr {}

impl Clone for FrozenCompactString {
    #[inline]
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl Default for FrozenCompactString {
    fn default() -> Self {
        Self::new("")
    }
}

impl Deref for FrozenCompactString {
    type Target = str;

    #[inline]
    fn deref(&self) -> &Self::Target {
        self.as_str()
    }
}

impl AsRef<str> for FrozenCompactString {
    #[inline]
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl Borrow<str> for FrozenCompactString {
    #[inline]
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

impl From<&str> for FrozenCompactString {
    #[inline]
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl From<String> for FrozenCompactString {
    #[inline]
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

impl From<CompactString> for FrozenCompactString {
    #[inline]
    fn from(value: CompactString) -> Self {
        Self::new(value)
    }
}

impl fmt::Debug for FrozenCompactString {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), formatter)
    }
}

impl fmt::Display for FrozenCompactString {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self.as_str(), formatter)
    }
}

impl Hash for FrozenCompactString {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

impl PartialEq for FrozenCompactString {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for FrozenCompactString {}

impl PartialEq<str> for FrozenCompactString {
    #[inline]
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for FrozenCompactString {
    #[inline]
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialOrd for FrozenCompactString {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for FrozenCompactString {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        self.as_str().cmp(other.as_str())
    }
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use alloc::string::{String, ToString};
    use alloc::vec::Vec;
    use core::hash::{Hash, Hasher};

    use proptest::prelude::*;
    use test_strategy::proptest;

    use super::{FrozenCompactString, FROZEN_INLINE_CAPACITY};

    #[test]
    fn size_and_option_size_are_16_bytes() {
        assert_eq!(size_of::<FrozenCompactString>(), 16);
        assert_eq!(size_of::<Option<FrozenCompactString>>(), 16);
    }

    #[test]
    fn inline_and_heap_boundaries() {
        for len in 0..=FROZEN_INLINE_CAPACITY {
            let text = "x".repeat(len);
            let frozen = FrozenCompactString::new(&text);
            assert_eq!(frozen.as_str(), text);
            assert_eq!(frozen.len(), len);
            assert!(!frozen.is_heap_allocated());
        }

        let text = "x".repeat(FROZEN_INLINE_CAPACITY + 1);
        let frozen = FrozenCompactString::new(&text);
        assert_eq!(frozen.as_str(), text);
        assert!(frozen.is_heap_allocated());
    }

    #[test]
    fn unicode_roundtrips() {
        for text in ["", "café", "🦀", "Python 🐍 and Rust 🦀"] {
            let frozen = FrozenCompactString::new(text);
            assert_eq!(frozen.as_str(), text);
            assert_eq!(frozen.is_empty(), text.is_empty());
        }
    }

    #[test]
    fn heap_clones_share_storage() {
        let frozen = FrozenCompactString::new("a string too long for inline storage");
        let clone = frozen.clone();
        assert_eq!(frozen.as_ptr(), clone.as_ptr());
        assert_eq!(frozen, clone);
        drop(frozen);
        assert_eq!(clone, "a string too long for inline storage");
    }

    #[test]
    fn hash_and_order_match_str() {
        #[derive(Default)]
        struct ByteHasher(u64);

        impl Hasher for ByteHasher {
            fn finish(&self) -> u64 {
                self.0
            }

            fn write(&mut self, bytes: &[u8]) {
                self.0 = bytes.iter().fold(self.0, |hash, byte| {
                    hash.wrapping_mul(16777619) ^ u64::from(*byte)
                });
            }
        }

        let strings = ["beta", "alpha", "a string too long for inline storage"];
        let frozen: BTreeSet<_> = strings.map(FrozenCompactString::new).into_iter().collect();
        assert_eq!(
            frozen
                .into_iter()
                .map(|value| value.to_string())
                .collect::<Vec<_>>(),
            ["a string too long for inline storage", "alpha", "beta"]
        );

        for text in strings {
            let mut expected = ByteHasher::default();
            text.hash(&mut expected);
            let mut actual = ByteHasher::default();
            FrozenCompactString::new(text).hash(&mut actual);
            assert_eq!(actual.finish(), expected.finish());
        }
    }

    #[proptest]
    fn arbitrary_strings_roundtrip(#[strategy(any::<String>())] text: String) {
        let frozen = FrozenCompactString::new(&text);
        prop_assert_eq!(frozen.as_str(), text.as_str());

        let clone = frozen.clone();
        prop_assert_eq!(clone.as_str(), text.as_str());
        prop_assert_eq!(clone, frozen);
    }
}
