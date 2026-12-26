use super::{ENTRY, FORMAT, HEADER, Kind, MAX_INDEX, Page, ROWS, Span};
use crate::{
    Result, book, game, plan,
    record::{Reader, hash_bytes},
    turns,
};
use taktvale_action::{camp::MAX_ACTIONS, frontier::MAX_TICKS};

/// A borrowed, verified directory. Does not borrow the product or own a file handle.
pub struct Index<'a> {
    entries: &'a [[u8; ENTRY]],
    product_len: usize,
    product_id: blake3::Hash,
    kind: Kind,
    count: u32,
}

struct Row {
    span: Span,
    first: u32,
    count: u32,
}

impl<'a> Index<'a> {
    /// The caller must pin the index ID independently of the storage being read.
    pub fn open(bytes: &'a [u8], expected: &str) -> Result<Self> {
        if !(HEADER + ENTRY..=MAX_INDEX).contains(&bytes.len()) {
            return Err("index_size");
        }
        if hash_bytes(expected)? != *blake3::hash(bytes).as_bytes() {
            return Err("index_digest");
        }
        let mut r = Reader(bytes);
        if r.take(8)? != FORMAT.as_bytes() {
            return Err("index_version");
        }
        let format = r.take(8)?;
        let product_len = r.number()? as usize;
        let count = r.number()?;
        let encoding = r.number()?;
        let n = r.number()? as usize;
        let product_id = blake3::Hash::from_bytes(r.array()?);
        let (entries, tail) = r.0.as_chunks::<ENTRY>();
        if !tail.is_empty() || entries.len() != n {
            return Err("index_size");
        }
        let kind = if format == crate::FORMAT.as_bytes() {
            if count > MAX_TICKS || product_len > crate::MAX_PRODUCT {
                return Err("index_limit");
            }
            match u8::try_from(encoding) {
                Ok(turns::DENSE) => Kind::Dense,
                Ok(turns::RUNS) => Kind::Runs,
                _ => return Err("index_encoding"),
            }
        } else if format == plan::FORMAT.as_bytes() && encoding == 0 {
            if count as usize > MAX_ACTIONS || product_len > plan::MAX_PLAN {
                return Err("index_limit");
            }
            Kind::Plan
        } else if format == game::FORMAT.as_bytes() && encoding == 0 {
            if count != 0 || n != 3 || product_len > game::MAX_GAME {
                return Err("index_game");
            }
            Kind::Game
        } else {
            return Err("index_product");
        };
        let index = Self {
            entries,
            product_len,
            product_id,
            kind,
            count,
        };
        index.validate()?;
        Ok(index)
    }

    fn row(&self, i: usize) -> Result<Row> {
        let mut r = Reader(self.entries.get(i).ok_or("index_entry")?);
        let offset = r.number()? as usize;
        let size = r.number()? as usize;
        let first = r.number()?;
        let count = r.number()?;
        let digest = blake3::Hash::from_bytes(r.array()?);
        let span = Span {
            product_len: self.product_len,
            offset,
            size,
            digest,
        };
        Ok(Row { span, first, count })
    }

    fn validate(&self) -> Result<()> {
        let mut offset = 0;
        let mut first = 0u32;
        for i in 0..self.entries.len() {
            let row = self.row(i)?;
            let size = row.span.size;
            if row.span.offset != offset || size == 0 || size > self.product_len - offset {
                return Err("index_coverage");
            }
            offset += size;
            if row.first != first || row.count > self.count - first {
                return Err("index_logical");
            }
            if i == 0 {
                let valid = match self.kind {
                    Kind::Dense | Kind::Runs => size > crate::HEADER + 3 * 32,
                    Kind::Plan => {
                        (plan::HEADER..=plan::MAX_PREFIX).contains(&size)
                            && (size - plan::HEADER).is_multiple_of(plan::SOURCE)
                    }
                    Kind::Game => size == game::HEADER,
                };
                if !valid || row.count != 0 {
                    return Err("index_prefix");
                }
            } else if self.kind != Kind::Game {
                let stride = self.kind.stride()?;
                let records = size / stride;
                if !size.is_multiple_of(stride)
                    || records > ROWS
                    || (i + 1 < self.entries.len() && records != ROWS)
                    || (row.count as usize) < records
                    || (self.kind != Kind::Runs && row.count as usize != records)
                {
                    return Err("index_page");
                }
            }
            first += row.count;
        }
        if offset != self.product_len || first != self.count {
            return Err("index_coverage");
        }
        if self.kind == Kind::Runs && offset - self.row(0)?.span.size >= 3 * self.count as usize {
            return Err("index_encoding");
        }
        if self.kind == Kind::Game {
            let common = self.row(1)?.span;
            let scene = self.row(2)?.span;
            if common.size > book::MAX_BOOK || scene.size > game::MAX_SCENE {
                return Err("index_game");
            }
            let header = game::header(common.size, scene.size, common.digest, scene.digest);
            self.row(0)?.span.verify(&header)?;
        }
        Ok(())
    }

    pub fn product_id(&self) -> blake3::Hash {
        self.product_id
    }
    pub fn product_len(&self) -> usize {
        self.product_len
    }
    pub fn count(&self) -> u32 {
        self.count
    }

    pub fn product_format(&self) -> &'static str {
        match self.kind {
            Kind::Dense | Kind::Runs => crate::FORMAT,
            Kind::Plan => plan::FORMAT,
            Kind::Game => game::FORMAT,
        }
    }

    /// Find the page containing a zero-based recorded turn or operation.
    pub fn page(&self, position: u32) -> Result<Page> {
        if position >= self.count {
            return Err("input_position");
        }
        let mut start = 1;
        if self.kind == Kind::Runs {
            let mut end = self.entries.len();
            while end - start > 1 {
                let mid = start + (end - start) / 2;
                if self.row(mid)?.first <= position {
                    start = mid;
                } else {
                    end = mid;
                }
            }
        } else {
            start += position as usize / ROWS;
        }
        let row = self.row(start)?;
        Ok(Page {
            span: row.span,
            first: row.first,
            count: row.count,
            kind: self.kind,
        })
    }

    /// Server-owned bytes. Use book::open for admission.
    pub fn book(&self) -> Result<Span> {
        if self.kind != Kind::Game {
            return Err("index_game");
        }
        Ok(self.row(1)?.span)
    }

    /// Opaque client bytes bound to a particular common product.
    pub fn scene(&self, expected_book: &str) -> Result<Span> {
        if hash_bytes(expected_book)? != *self.book()?.digest.as_bytes() {
            return Err("scene_dependency");
        }
        Ok(self.row(2)?.span)
    }
}
