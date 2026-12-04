//! Explorer expects shell paths, while the scanner retains verbatim Win32 paths.
//! Preserve UTF-16 units, including names that cannot be represented as UTF-8.
pub(crate) fn explorer_units(path: &[u16]) -> Vec<u16> {
    const PREFIX: &[u16] = &[92, 92, 63, 92]; // \\?\
    const UNC: &[u16] = &[92, 92, 63, 92, 85, 78, 67, 92]; // \\?\UNC\
    if let Some(rest) = path.strip_prefix(UNC) {
        return [vec![92, 92], rest.to_vec()].concat();
    }
    if path.starts_with(PREFIX)
        && path.len() >= 7
        && matches!(path[4], 65..=90 | 97..=122)
        && path[5..7] == [58, 92]
    {
        return path[4..].to_vec();
    }
    path.to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_paths_remove_only_supported_verbatim_prefixes() {
        for (input, expected) in [
            (r"\\?\C:\Code\ação", r"C:\Code\ação"),
            (r"\\?\UNC\server\share\folder", r"\\server\share\folder"),
            (r"C:\Code", r"C:\Code"),
            (r"\\?\Volume{123}\folder", r"\\?\Volume{123}\folder"),
        ] {
            assert_eq!(
                explorer_units(&input.encode_utf16().collect::<Vec<_>>()),
                expected.encode_utf16().collect::<Vec<_>>()
            );
        }
        let mut non_unicode: Vec<u16> = r"\\?\C:\Code\".encode_utf16().collect();
        non_unicode.push(0xD800);
        assert_eq!(explorer_units(&non_unicode), non_unicode[4..]);
    }
}
