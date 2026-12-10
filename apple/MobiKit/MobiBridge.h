#ifndef MobiBridge_h
#define MobiBridge_h

#include <stddef.h>

/// Converts a MOBI, AZW or AZW3 file into an unpacked EPUB folder.
///
/// Writes `mimetype`, `META-INF/container.xml` and `OEBPS/...` into `output_dir`,
/// which must exist. Returns 0 on success; otherwise writes a message to `error`.
int mobikit_export_epub(const char *input_path, const char *output_dir, char *error, size_t error_size);

#endif
