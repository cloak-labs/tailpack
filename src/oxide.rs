//! Vendored Tailwind extractor. See vendor/tailwindcss/README.md for the upstream pin.

// The original ClassifyBytes derive lives in an unpublished proc-macro crate.
// Interpret its literal bytes and ranges as Rust patterns at compile time.
// Later annotations take precedence, just like the upstream lookup tables.
macro_rules! classify_bytes {
    (
        #[derive($($derive:ident),+)]
        enum $name:ident {
            $($(#[$kind:ident($($pattern:pat),+)])+ $variant:ident,)+
            default $fallback:ident,
        }
    ) => {
        #[derive($($derive),+)]
        enum $name { $($variant,)+ $fallback }

        impl $name {
            const TABLE: [Self; 256] = {
                let mut table = [Self::$fallback; 256];
                let mut i = 0;
                while i < table.len() {
                    $($(
                        if matches!(i as u8, $($pattern)|+) {
                            table[i] = Self::$variant;
                        }
                    )+)+
                    i += 1;
                }
                table
            };
        }

        impl From<u8> for $name {
            fn from(byte: u8) -> Self {
                Self::TABLE[byte as usize]
            }
        }

        impl From<&u8> for $name {
            fn from(byte: &u8) -> Self {
                Self::from(*byte)
            }
        }
    };
}

#[rustfmt::skip]
#[path = "../vendor/tailwindcss/src/cursor.rs"]
mod cursor;
#[rustfmt::skip]
#[path = "../vendor/tailwindcss/src/extractor/mod.rs"]
pub(crate) mod extractor;
#[rustfmt::skip]
#[path = "../vendor/tailwindcss/src/scanner/mod.rs"]
pub(crate) mod scanner;
#[cfg(test)]
#[rustfmt::skip]
#[path = "../vendor/tailwindcss/src/throughput.rs"]
mod throughput;

#[cfg(test)]
mod tests {
    classify_bytes! {
        #[derive(Debug, Clone, Copy, PartialEq)]
        enum Class {
            #[bytes_range(b'0'..=b'9', 0x80..=0xff)]
            #[bytes(b'.')]
            Common,
            #[bytes(b'9', b':')]
            Specific,
            default Other,
        }
    }

    #[test]
    fn byte_table_preserves_fallback_ranges_and_last_match() {
        for byte in 0..=u8::MAX {
            let expected = match byte {
                b'9' | b':' => Class::Specific,
                b'.' | b'0'..=b'8' | 0x80..=0xff => Class::Common,
                _ => Class::Other,
            };
            assert_eq!(Class::from(byte), expected);
            assert_eq!(Class::from(&byte), expected);
        }
    }
}
