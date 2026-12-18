// Replacement for SolveSpace's platform/platformbase.cpp for the LIBRARY
// build, avoiding a mimalloc dependency. Mirrors the upstream contract:
// zero-initialized arena allocations, freed wholesale by FreeAllTemporary.
// See third_party/libslvs/README.md.

#include <cstdarg>
#include <cstdio>
#include <cstring>
#include <memory>
#include <vector>

#include "util.h"
#include "platform/platform.h"

namespace SolveSpace {
namespace Platform {

void DebugPrint(const char *fmt, ...) {
    va_list va;
    va_start(va, fmt);
    vfprintf(stderr, fmt, va);
    va_end(va);
}

static thread_local std::vector<std::unique_ptr<char[]>> TempArena;

void *AllocTemporary(size_t size) {
    auto block = std::make_unique<char[]>(size);
    void *ptr = block.get();
    memset(ptr, 0, size);
    TempArena.push_back(std::move(block));
    return ptr;
}

void FreeAllTemporary() {
    TempArena.clear();
}

}
}
