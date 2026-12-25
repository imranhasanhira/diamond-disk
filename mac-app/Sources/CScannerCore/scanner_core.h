#ifndef SCANNER_CORE_H
#define SCANNER_CORE_H

#pragma once

#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#define DD_FLAG_DIR         FLAG_DIR
#define DD_FLAG_HIDDEN      FLAG_HIDDEN
#define DD_FLAG_SYMLINK     FLAG_SYMLINK
#define DD_FLAG_PERM_DENIED FLAG_PERM_DENIED
#define DD_FLAG_PURGEABLE   FLAG_PURGEABLE
#define DD_FLAG_SIP         FLAG_SIP
#define DD_FLAG_DELETED     FLAG_DELETED
#define DD_FLAG_VIRTUAL     FLAG_VIRTUAL
#define DD_FLAG_PACKAGE     FLAG_PACKAGE
#define DD_FLAG_PARTIAL     FLAG_PARTIAL
#define DD_FLAG_BLOAT       FLAG_BLOAT
#define DD_FLAG_CLOUD_PLACEHOLDER FLAG_CLOUD_PLACEHOLDER

size_t scanner_malloc_zone_pressure_relief(void);


/**
 * 256 KB scratch buffer length in `u64` words (8-byte aligned).
 */
#define BULK_BUF_WORDS ((256 * 1024) / 8)

/**
 * Marker bitmask gathered while listing a directory's immediate entries.
 */
#define MARK_GIT (1 << 0)

#define MARK_CARGO (1 << 1)

#define MARK_PACKAGE_JSON (1 << 2)

#define MARK_VENV_CFG (1 << 3)

#define MARK_CACHE_TAG (1 << 4)

#define MARK_PUBSPEC (1 << 5)

#define MARK_GRADLE (1 << 6)

#define MARK_MAVEN (1 << 7)

#define MARK_PODFILE (1 << 8)

#define MARK_CMAKE_CACHE (1 << 9)

#define MARK_DOTNET_PROJ (1 << 10)

#define CARE_STATE_RUNNING 0

#define CARE_STATE_DONE 1

#define CARE_STATE_CANCELLED 2

#define CARE_STATE_ERROR 3

#define DAY_MS (((24 * 60) * 60) * 1000)

#define OLD_DOWNLOAD_MS (90 * DAY_MS)

#define SCANNER_CORE_VERSION 65536

#define EDGE_BYTES (64 * 1024)

#define IO_BUF_BYTES (1024 * 1024)

/**
 * Maximum uncompressed size of a single filename block (64 KiB).
 */
#define BLOCK_SIZE 65536

#define FLAG_DIR (1 << 0)

#define FLAG_HIDDEN (1 << 1)

#define FLAG_SYMLINK (1 << 2)

#define FLAG_PERM_DENIED (1 << 3)

#define FLAG_PURGEABLE (1 << 4)

#define FLAG_SIP (1 << 5)

#define FLAG_DELETED (1 << 6)

#define FLAG_VIRTUAL (1 << 7)

#define FLAG_PACKAGE (1 << 8)

#define FLAG_PARTIAL (1 << 9)

#define FLAG_BLOAT (1 << 10)

#define FLAG_CLOUD_PLACEHOLDER (1 << 11)

/**
 * Sentinel parent value for synthetic root node (index 0).
 */
#define NO_PARENT UINT32_MAX

/**
 * Maximum arenas encodable in the top 4 bits of packed parent refs.
 */
#define MAX_ARENAS 16

/**
 * Maximum local nodes per arena (28 bits = 268,435,456).
 */
#define LOCAL_IDX_MASK 268435455

#define MEDIA_SSD 0

#define MEDIA_HDD 1

#define MEDIA_REMOVABLE 2

#define MEDIA_NETWORK 3

#define MEDIA_OPTICAL 4

#define MEDIA_VIRTUAL 5

#define ATTR_ATTRIBUTE_LIST 32

#define ATTR_FILE_NAME 48

#define ATTR_DATA 128

#define ATTR_END 4294967295

#define ROOT_RECORD 5

#define NS_POSIX 0

#define NS_WIN32 1

#define NS_DOS 2

#define NS_WIN32_DOS 3

#define MAX_D1 64

#define MAX_D2 256

/**
 * "Other" overflow slot for depth-1 buckets (and direct files of scan roots).
 */
#define OTHER_D1 63

/**
 * Sentinel: bucket not assigned at this depth.
 */
#define NO_BUCKET UINT8_MAX

/**
 * Sentinel: directory is deeper than depth 2 (or d2 table full); contributes to d1 only.
 */
#define NO_D2 254

/**
 * Canonical rebuildable bloat / high-impact folder categories.
 */
enum BloatKind
#if __STDC_VERSION__ >= 202311L
  : uint8_t
#endif // __STDC_VERSION__ >= 202311L
 {
  NODE_MODULES = 1,
  RUST_BUILD = 2,
  WEB_BUILD = 3,
  PYTHON_ENV = 4,
  GO_CACHE = 5,
  JAVA_BUILD = 6,
  FLUTTER_BUILD = 7,
  CPP_BUILD = 8,
  TERRAFORM = 9,
  PACKAGE_CACHE = 10,
  XCODE = 11,
  AI_MODELS = 12,
  APP_CACHE = 13,
  TRASH = 14,
  GIT_WORKTREE = 15,
};
#if __STDC_VERSION__ >= 202311L
typedef enum BloatKind BloatKind;
#else
typedef uint8_t BloatKind;
#endif // __STDC_VERSION__ >= 202311L

typedef struct CareTaskHandle CareTaskHandle;

typedef struct ScanHandle ScanHandle;

typedef struct CareProgress {
  uint8_t state;
  uint64_t done;
  uint64_t total;
  uint8_t phase[64];
  uint8_t current[256];
} CareProgress;

/**
 * Optional OS-native trash callback (used by macOS Swift frontend to call `FileManager().trashItem(at:)`).
 * Return contract: `0 = ok, 1 = locked/in-use, 2 = denied/TCC, 3 = gone, 4 = other error`.
 */
typedef int (*TrashCallback)(const char*);

typedef struct ScanConfig {
  const char *const *target_paths;
  size_t target_count;
  const char *const *exclude_paths;
  size_t exclude_count;
  uint8_t thread_count;
} ScanConfig;

typedef struct ScanProgress {
  uint64_t files_scanned;
  uint64_t bytes_scanned;
  uint64_t total_volume_used_bytes;
  uint32_t permission_denied_count;
  uint8_t state;
  int32_t error_code;
} ScanProgress;

typedef struct LivePreviewNode {
  uint32_t name_offset;
  uint16_t name_len;
  uint8_t depth;
  /**
   * For depth-2 nodes: index of its depth-1 parent within the output array.
   */
  uint8_t parent_idx;
  uint64_t bytes;
} LivePreviewNode;

/**
 * C FFI transfer DTO for viewport slices (strictly 24 bytes).
 */
typedef struct FileNode {
  uint64_t size_bytes;
  uint32_t parent;
  uint32_t name_offset;
  uint16_t name_len;
  uint16_t flags;
} FileNode;

typedef struct NodeSummary {
  uint64_t allocated_bytes;
  uint32_t item_count;
  uint32_t parent_id;
  uint16_t flags;
} NodeSummary;

typedef struct RescanProgress {
  uint64_t files_scanned;
  uint64_t bytes_scanned;
  uint8_t running;
} RescanProgress;

typedef struct LiveWatchStatus {
  uint8_t active;
  uint64_t generation;
  uint8_t overflow;
  uint64_t events_applied;
} LiveWatchStatus;

/**
 * Fixed-layout volume record for `scanner_list_volumes`.
 */
typedef struct VolumeInfoC {
  uint8_t mount_path[512];
  uint8_t display_name[256];
  uint8_t filesystem[64];
  uint64_t total_bytes;
  uint64_t used_bytes;
  uint64_t free_bytes;
  uint64_t purgeable_bytes;
  uint8_t media_class;
  uint8_t read_only;
  uint8_t recommended_threads;
  uint8_t _pad;
} VolumeInfoC;

/**
 * On-demand File Inspector metadata.
 */
typedef struct InspectorMeta {
  uint64_t allocated_bytes;
  uint64_t logical_bytes;
  uint64_t inode;
  uint32_t link_count;
  int64_t created_epoch;
  int64_t modified_epoch;
  uint32_t mode_or_attrs;
} InspectorMeta;

#define BloatKind_ALL { BloatKind_NodeModules, BloatKind_RustBuild, BloatKind_WebBuild, BloatKind_PythonEnv, BloatKind_GoCache, BloatKind_JavaBuild, BloatKind_FlutterBuild, BloatKind_CppBuild, BloatKind_Terraform, BloatKind_PackageCache, BloatKind_Xcode, BloatKind_AiModels, BloatKind_AppCache, BloatKind_Trash, BloatKind_GitWorktree, }

void scanner_free_string(char *ptr);

uint8_t care_task_poll(const struct CareTaskHandle *handle, struct CareProgress *out_progress);

void care_task_cancel(const struct CareTaskHandle *handle);

char *care_task_poll_partial_json(const struct CareTaskHandle *handle,
                                  uint64_t last_seen_gen,
                                  uint64_t *out_gen);

char *care_task_take_result_json(const struct CareTaskHandle *handle);

void care_task_free(struct CareTaskHandle *handle);

struct CareTaskHandle *care_start_junk_scan(void);

struct CareTaskHandle *care_start_junk_clean(const char *const *ids,
                                             size_t count,
                                             TrashCallback trash_cb);

struct CareTaskHandle *care_start_space_summary(const struct ScanHandle *scan_handle,
                                                const char *root_path);

struct CareTaskHandle *care_start_large_files(const struct ScanHandle *scan_handle,
                                              uint64_t min_bytes,
                                              uint32_t max_results);

struct CareTaskHandle *care_start_duplicates(uint64_t min_bytes, uint32_t max_groups);

struct CareTaskHandle *care_start_apps_list(void);

struct CareTaskHandle *care_start_leftovers_scan(void);

struct CareTaskHandle *care_trash_leftovers(const char *const *paths,
                                            size_t count,
                                            TrashCallback trash_cb);

uint64_t care_reclaimable_bytes_for_path(const char *path);

char *care_list_startup_json(void);

char *care_set_startup_item(const char *id, int enabled);

char *care_uninstall_app(const char *id, TrashCallback trash_cb);

char *care_get_protection_json(void);

char *care_local_advice_json(const char *question);

char *care_save_feedback_json(const char *kind,
                              uint8_t rating,
                              const char *message,
                              const char *email,
                              int include_sys);

uint8_t care_is_allowed_external_url(const char *url);

char *care_list_local_snapshots_json(const char *mount_path);

char *care_get_whitelist_json(void);

uint8_t care_add_whitelist_entry(const char *entry);

uint8_t care_remove_whitelist_entry(const char *entry);

char *care_get_operation_history_json(uint32_t limit);

uint8_t care_clear_operation_history(void);

char *care_inspect_worktree_json(const char *path);

char *care_list_maintenance_tasks_json(void);

char *care_run_maintenance_task_json(const char *id);

struct CareTaskHandle *care_start_purge_scan(void);

struct CareTaskHandle *care_start_installers_scan(void);

char *care_inspect_app_removal_json(const char *id);

uint32_t scanner_version(void);

struct ScanHandle *scanner_start(const struct ScanConfig *config);

void scanner_poll_progress(const struct ScanHandle *handle, struct ScanProgress *out_progress);

size_t scanner_poll_live_preview(const struct ScanHandle *handle,
                                 struct LivePreviewNode *out_nodes,
                                 size_t max_nodes,
                                 uint8_t *out_name_buf,
                                 size_t name_buf_len);

void scanner_cancel(struct ScanHandle *handle);

void scanner_free(struct ScanHandle *handle);

bool scanner_write_snapshot_fd(const struct ScanHandle *handle, int fd);

struct ScanHandle *scanner_open_mmap_fd(int fd);

size_t scanner_get_children(const struct ScanHandle *handle,
                            uint32_t parent_node_id,
                            uint32_t offset,
                            uint32_t limit,
                            bool include_hidden,
                            struct FileNode *out_nodes,
                            uint32_t *out_node_ids);

size_t scanner_get_child_count(const struct ScanHandle *handle,
                               uint32_t parent_node_id,
                               bool include_hidden);

size_t scanner_get_node_name(const struct ScanHandle *handle,
                             uint32_t node_id,
                             uint8_t *out_buf,
                             size_t buf_len);

size_t scanner_get_full_path(const struct ScanHandle *handle,
                             uint32_t node_id,
                             uint8_t *out_buf,
                             size_t buf_len);

bool scanner_get_node_summary(const struct ScanHandle *handle,
                              uint32_t node_id,
                              struct NodeSummary *out_summary);

size_t scanner_search(const struct ScanHandle *handle,
                      const char *query,
                      uint64_t min_size,
                      uint16_t required_flags,
                      bool include_hidden,
                      uint32_t max_results,
                      uint32_t *out_node_ids);

bool scanner_mark_deleted(struct ScanHandle *handle, uint32_t node_id);

bool scanner_rescan_node(struct ScanHandle *handle, uint32_t node_id);

void scanner_poll_rescan_progress(const struct ScanHandle *handle,
                                  struct RescanProgress *out_progress);

bool scanner_rescan_in_progress(const struct ScanHandle *handle);

bool scanner_live_capability(const struct ScanHandle *handle, uint8_t *out_reason);

bool scanner_live_start(struct ScanHandle *handle);

void scanner_live_stop(struct ScanHandle *handle);

void scanner_live_poll(const struct ScanHandle *handle, struct LiveWatchStatus *out_status);

size_t scanner_get_denied_nodes(const struct ScanHandle *handle,
                                uint32_t offset,
                                uint32_t limit,
                                uint32_t *out_node_ids);

size_t scanner_list_volumes(struct VolumeInfoC *out, size_t max_count);

/**
 * Returns 0 = safe, 1 = soft warning, 2 = hard blocked.
 */
uint8_t scanner_evaluate_safety(const char *path,
                                uint16_t flags,
                                bool is_read_only,
                                bool is_ejected);

bool scanner_get_inspector_meta(const char *path, struct InspectorMeta *out_meta);

bool scanner_write_snapshot_named(const struct ScanHandle *handle, const char *mapping_name_utf8);

struct ScanHandle *scanner_open_mmap_named(const char *mapping_name_utf8);

#endif  /* SCANNER_CORE_H */
