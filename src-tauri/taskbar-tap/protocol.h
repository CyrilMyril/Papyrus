#pragma once

#include <cstdint>
#include <guiddef.h>

// Fixed COM CLSID for Papyrus Taskbar TAP v4 (in-process via InitializeXamlDiagnosticsEx; no registry entries required)
// {AB6F9E74-CD50-424B-BE81-5F740C3D9066}
static const CLSID CLSID_PAPYRUS_TASKBAR_TAP = {
    0xab6f9e74,
    0xcd50,
    0x424b,
    { 0xbe, 0x81, 0x5f, 0x74, 0x0c, 0x3d, 0x90, 0x66 }
};

static constexpr wchar_t PAPYRUS_TASKBAR_PIPE[] = L"\\\\.\\pipe\\PapyrusTaskbarTap_v4";
static constexpr wchar_t PAPYRUS_TASKBAR_PIPE_V3[] = L"\\\\.\\pipe\\PapyrusTaskbarTap_v3";
static constexpr wchar_t PAPYRUS_TASKBAR_PIPE_V2[] = L"\\\\.\\pipe\\PapyrusTaskbarTap_v2";
static constexpr wchar_t PAPYRUS_TASKBAR_PIPE_V1[] = L"\\\\.\\pipe\\PapyrusTaskbarTap";

static constexpr uint32_t PAPYRUS_TASKBAR_MAGIC_REQ = 0x50544231u; // 'PTB1'
static constexpr uint32_t PAPYRUS_TASKBAR_MAGIC_ACK = 0x50544232u; // 'PTB2'
static constexpr uint32_t PAPYRUS_TASKBAR_PROTO_VERSION = 4u;

enum PapyrusTaskbarCommand : uint32_t {
    PAPYRUS_CMD_APPLY = 1u,
    PAPYRUS_CMD_RESTORE = 2u,
    PAPYRUS_CMD_PING = 3u,
    PAPYRUS_CMD_UNLOAD = 4u,
};

enum PapyrusTaskbarStyle : uint8_t {
    PAPYRUS_STYLE_DEFAULT = 0,
    PAPYRUS_STYLE_SOLID = 1,
    PAPYRUS_STYLE_ACRYLIC = 2,
    PAPYRUS_STYLE_BLUR = 3,
    PAPYRUS_STYLE_TRANSPARENT = 4,
};

enum PapyrusTaskbarLayout : uint8_t {
    PAPYRUS_LAYOUT_FULL_WIDTH = 0,
    PAPYRUS_LAYOUT_SPLIT_DOCK = 1,
    PAPYRUS_LAYOUT_COMPACT_BAR = 2,
};

#pragma pack(push, 1)
struct TaskbarConfigPacket {
    uint32_t magic;
    uint32_t version;
    uint32_t command;
    uint32_t host_pid;
    uint8_t enabled;
    uint8_t style;
    uint8_t layout;
    uint8_t show_border;
    uint8_t apply_secondary;
    uint8_t tint_r;
    uint8_t tint_g;
    uint8_t tint_b;
    uint8_t opacity;
    uint8_t corner_radius;
    uint8_t bottom_margin;
    uint8_t side_margin; // Compact Bar tightness percentage (0..100)
    uint8_t dock_padding;
    uint8_t maximized_override;
    uint8_t maximized_style;
    uint8_t maximized_full_width;
    uint8_t primary_maximized;
    uint8_t secondary_maximized;
    uint8_t reserved[6];
};

struct TaskbarAckPacket {
    uint32_t magic;
    uint32_t status;
    uint32_t tracked_frames;
    uint32_t primary_frames;
    uint32_t secondary_frames;
};
#pragma pack(pop)

static_assert(sizeof(TaskbarConfigPacket) == 40, "TaskbarConfigPacket must be 40 bytes");
static_assert(sizeof(TaskbarAckPacket) == 20, "TaskbarAckPacket must be 20 bytes");
