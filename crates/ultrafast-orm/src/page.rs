use crate::jdbc::DataAccessError;

/// Spring Data `PageRequest`: a nonnegative zero-based page and positive size.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Pageable {
    size: i64,
    offset: i64,
}

impl Pageable {
    /// Validates the size and checked offset before issuing SQL.
    pub fn new(index: i64, size: i64) -> Result<Self, DataAccessError> {
        let offset = index.checked_mul(size).filter(|_| index >= 0 && size > 0);
        match offset {
            Some(offset) => Ok(Self { size, offset }),
            None => Err(DataAccessError::InvalidDataAccessApiUsage(
                "page index must be nonnegative, size positive, and offset representable".into(),
            )),
        }
    }

    /// Number of rows requested.
    pub fn size(self) -> i64 {
        self.size
    }

    /// Offset from the beginning of the result set.
    pub fn offset(self) -> i64 {
        self.offset
    }
}

/// Spring Data `Page<T>`: owned results plus page metadata.
#[derive(Debug, PartialEq, Eq)]
pub struct Page<T> {
    /// Rows in this page.
    pub content: Vec<T>,
    /// Total rows matching the query.
    pub total_elements: i64,
    /// Request that produced the page.
    pub pageable: Pageable,
}

impl<T> Page<T> {
    /// Spring Data `PageableExecutionUtils#getPage`: skip the count for partial pages
    /// when the total can be derived from the page contents.
    pub async fn from_content(
        content: Vec<T>,
        pageable: Pageable,
        count: impl Future<Output = Result<i64, DataAccessError>>,
    ) -> Result<Self, DataAccessError> {
        let len = content.len() as i64;
        let estimate = if len < pageable.size && (pageable.offset == 0 || len != 0) {
            pageable.offset.checked_add(len)
        } else {
            None
        };
        let total_elements = match estimate {
            Some(total) => total,
            None => count.await?,
        };
        Ok(Self {
            content,
            total_elements,
            pageable,
        })
    }

    /// Number of pages, rounded up.
    pub fn total_pages(&self) -> i64 {
        let size = self.pageable.size;
        self.total_elements / size + i64::from(self.total_elements % size > 0)
    }
}
