#include "MobiBridge.h"

#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>

#include "mobi.h"

static const char *kContainer =
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"
    "<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\">\n"
    "  <rootfiles>\n"
    "    <rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/>\n"
    "  </rootfiles>\n"
    "</container>";

static int write_file(const char *dir, const char *name, const unsigned char *data, size_t size) {
    char path[4096];
    snprintf(path, sizeof(path), "%s/%s", dir, name);
    FILE *file = fopen(path, "wb");
    if (file == NULL) {
        return -1;
    }
    size_t written = size > 0 ? fwrite(data, 1, size, file) : 0;
    fclose(file);
    return written == size ? 0 : -1;
}

static int write_parts(const char *dir, const MOBIPart *part, const char *prefix, int skip_first) {
    char name[256];
    if (skip_first && part != NULL) {
        part = part->next;
    }
    for (; part != NULL; part = part->next) {
        if (part->size == 0) {
            continue;
        }
        MOBIFileMeta meta = mobi_get_filemeta_by_type(part->type);
        if (meta.type == T_OPF) {
            snprintf(name, sizeof(name), "content.opf");
        } else {
            snprintf(name, sizeof(name), "%s%05zu.%s", prefix, part->uid, meta.extension);
        }
        if (write_file(dir, name, part->data, part->size) != 0) {
            return -1;
        }
    }
    return 0;
}

int mobikit_export_epub(const char *input_path, const char *output_dir, char *error, size_t error_size) {
    MOBIData *m = mobi_init();
    if (m == NULL) {
        snprintf(error, error_size, "Kein Speicher");
        return -1;
    }
    FILE *file = fopen(input_path, "rb");
    if (file == NULL) {
        snprintf(error, error_size, "Datei nicht lesbar (%s)", strerror(errno));
        mobi_free(m);
        return -1;
    }
    MOBI_RET ret = mobi_load_file(m, file);
    fclose(file);
    if (ret != MOBI_SUCCESS) {
        snprintf(error, error_size, "MOBI nicht lesbar (Fehler %d)", (int)ret);
        mobi_free(m);
        return -1;
    }
    if (mobi_is_encrypted(m)) {
        snprintf(error, error_size, "Das Buch ist mit DRM geschützt");
        mobi_free(m);
        return -1;
    }
    if (mobi_is_replica(m)) {
        snprintf(error, error_size, "Print-Replica-Bücher werden nicht unterstützt");
        mobi_free(m);
        return -1;
    }
    MOBIRawml *rawml = mobi_init_rawml(m);
    if (rawml == NULL) {
        snprintf(error, error_size, "Kein Speicher");
        mobi_free(m);
        return -1;
    }
    ret = mobi_parse_rawml(rawml, m);
    if (ret != MOBI_SUCCESS) {
        snprintf(error, error_size, "Umwandlung fehlgeschlagen (Fehler %d)", (int)ret);
        mobi_free_rawml(rawml);
        mobi_free(m);
        return -1;
    }

    char oebps[4096], metainf[4096];
    snprintf(oebps, sizeof(oebps), "%s/OEBPS", output_dir);
    snprintf(metainf, sizeof(metainf), "%s/META-INF", output_dir);
    mkdir(oebps, 0755);
    mkdir(metainf, 0755);

    int result = 0;
    result |= write_file(output_dir, "mimetype", (const unsigned char *)"application/epub+zip", 20);
    result |= write_file(metainf, "container.xml", (const unsigned char *)kContainer, strlen(kContainer));
    result |= write_parts(oebps, rawml->markup, "part", 0);
    result |= write_parts(oebps, rawml->flow, "flow", 1);
    result |= write_parts(oebps, rawml->resources, "resource", 0);

    mobi_free_rawml(rawml);
    mobi_free(m);
    if (result != 0) {
        snprintf(error, error_size, "Schreiben fehlgeschlagen");
        return -1;
    }
    return 0;
}
