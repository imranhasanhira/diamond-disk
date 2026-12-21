// Empty translation unit so SPM emits CScannerCore.o when linking header-only module.
#include "scanner_core.h"
#include <malloc/malloc.h>

size_t scanner_malloc_zone_pressure_relief(void) {
    return malloc_zone_pressure_relief(NULL, 0);
}
