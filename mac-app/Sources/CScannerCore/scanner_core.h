#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct ScanHandle ScanHandle;

typedef struct {
    uint64_t size_bytes;
    uint32_t parent;
    uint32_t name_offset;
    uint16_t name_len;
    uint16_t flags;
} FileNode;

typedef struct {
    const char* const* target_paths;
    size_t             target_count;
    const char* const* exclude_paths;
    size_t             exclude_count;
    uint8_t            thread_count; // 0 = auto (clamped to 1..=16)
} ScanConfig;

typedef struct {
    uint64_t files_scanned;
    uint64_t bytes_scanned;
    uint64_t total_volume_used_bytes; // 0 for sub-folder scans (indeterminate)
    uint32_t permission_denied_count;
    uint8_t  state;      // 0=Running, 1=Merging, 2=Done, 3=Cancelled, 4=Error
    int32_t  error_code; // errno when state == 4 (e.g., EIO/ENXIO on eject)
} ScanProgress;

typedef struct {
    uint64_t allocated_bytes;
    uint32_t item_count; // >0 for directories, 1 for files
    uint32_t parent_id;
    uint16_t flags;
} NodeSummary;

// Flag constants matching Rust node::FLAG_*
#define DD_FLAG_DIR         (1u << 0)
#define DD_FLAG_HIDDEN      (1u << 1)
#define DD_FLAG_SYMLINK     (1u << 2)
#define DD_FLAG_PERM_DENIED (1u << 3)
#define DD_FLAG_PURGEABLE   (1u << 4)
#define DD_FLAG_SIP         (1u << 5)
#define DD_FLAG_DELETED     (1u << 6)
#define DD_FLAG_VIRTUAL     (1u << 7)
#define DD_FLAG_PACKAGE     (1u << 8)

// Lifecycle, Control & Zero-Copy Shared Memory Handoff
uint32_t    scanner_version(void);
ScanHandle* scanner_start(const ScanConfig* config);
void        scanner_poll_progress(const ScanHandle* handle, ScanProgress* out_progress);
void        scanner_cancel(ScanHandle* handle);
void        scanner_free(ScanHandle* handle);
bool        scanner_write_snapshot_fd(const ScanHandle* handle, int fd);
ScanHandle* scanner_open_mmap_fd(int fd);

// Viewport-Only Tree Queries (Zero-Copy Reads)
// Note: scanner_get_node_name and scanner_get_full_path write raw UTF-8 (no NUL)
// and return the exact byte length required. If out_buf == NULL or buf_len == 0,
// they return required length without writing; otherwise they copy min(len, buf_len).
size_t      scanner_get_children(const ScanHandle* handle, uint32_t parent_node_id,
                                 uint32_t offset, uint32_t limit, bool include_hidden,
                                 FileNode* out_nodes, uint32_t* out_node_ids);
size_t      scanner_get_child_count(const ScanHandle* handle, uint32_t parent_node_id,
                                    bool include_hidden);
size_t      scanner_get_node_name(const ScanHandle* handle, uint32_t node_id,
                                  uint8_t* out_buf, size_t buf_len);
size_t      scanner_get_full_path(const ScanHandle* handle, uint32_t node_id,
                                  uint8_t* out_buf, size_t buf_len);
bool        scanner_get_node_summary(const ScanHandle* handle, uint32_t node_id,
                                     NodeSummary* out_summary);

// In-Memory Search & Live Mutation
size_t      scanner_search(const ScanHandle* handle, const char* query,
                           uint64_t min_size, uint16_t required_flags,
                           bool include_hidden, uint32_t max_results,
                           uint32_t* out_node_ids);
bool        scanner_mark_deleted(ScanHandle* handle, uint32_t node_id);
bool        scanner_rescan_node(ScanHandle* handle, uint32_t node_id);
size_t      scanner_get_denied_nodes(const ScanHandle* handle, uint32_t offset,
                                     uint32_t limit, uint32_t* out_node_ids);
