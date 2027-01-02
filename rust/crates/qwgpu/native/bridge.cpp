#include "render/temporal.h"

extern "C" qw::Temporal* qw_temporal(VkPhysicalDevice pd, VkDevice device, uint32_t w, uint32_t h, uint32_t dw, uint32_t dh) noexcept {
    try {
        if (!qw::Temporal::supported(pd)) return nullptr;
        std::string error;
        return qw::Temporal::create(pd, device, w, h, dw, dh, error).release();
    } catch (...) {
        return nullptr;
    }
}

extern "C" void qw_destroy_temporal(qw::Temporal* t) noexcept { delete t; }

extern "C" bool qw_accumulate(qw::Temporal* t, VkCommandBuffer cmd, const qw::Temporal::Frame* f) noexcept {
    try {
        return t->record(cmd, *f);
    } catch (...) {
        return false;
    }
}
