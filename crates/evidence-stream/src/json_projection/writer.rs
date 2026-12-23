// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Bounded streaming writes for retained JSON event arrays.

use alloc::vec::Vec;

pub(super) struct BoundedJsonWriter<'buffer> {
    buffer: &'buffer mut Vec<u8>,
    limit: u64,
    written: u64,
    limit_reached: bool,
    count_overflowed: bool,
}

impl<'buffer> BoundedJsonWriter<'buffer> {
    pub(super) const fn new(buffer: &'buffer mut Vec<u8>, limit: u64) -> Self {
        Self {
            buffer,
            limit,
            written: 0,
            limit_reached: false,
            count_overflowed: false,
        }
    }

    pub(super) const fn written(&self) -> u64 {
        self.written
    }

    pub(super) const fn limit_reached(&self) -> bool {
        self.limit_reached
    }

    pub(super) const fn count_overflowed(&self) -> bool {
        self.count_overflowed
    }
}

impl std::io::Write for BoundedJsonWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let Ok(requested) = u64::try_from(buf.len()) else {
            self.count_overflowed = true;
            return Err(std::io::Error::other("JSON byte counter overflow"));
        };
        let Some(remaining) = self.limit.checked_sub(self.written) else {
            self.count_overflowed = true;
            return Err(std::io::Error::other("JSON byte counter overflow"));
        };
        let admitted = requested.min(remaining);
        let Ok(admitted_len) = usize::try_from(admitted) else {
            self.count_overflowed = true;
            return Err(std::io::Error::other("JSON byte counter overflow"));
        };
        let Some(next_written) = self.written.checked_add(admitted) else {
            self.count_overflowed = true;
            return Err(std::io::Error::other("JSON byte counter overflow"));
        };
        self.buffer.extend_from_slice(&buf[..admitted_len]);
        self.written = next_written;

        if requested > remaining {
            self.limit_reached = true;
            if admitted_len == 0 {
                return Err(std::io::Error::other("JSON byte limit reached"));
            }
        }
        Ok(admitted_len)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
