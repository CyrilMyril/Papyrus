#define WIN32_LEAN_AND_MEAN
#define NOMINMAX

#include <windows.h>
#include <unknwn.h>
#include <ocidl.h>
#include <xamlOM.h>
#include <shlobj.h>

#ifdef GetCurrentTime
#undef GetCurrentTime
#endif

#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.UI.h>
#include <winrt/Windows.UI.Core.h>
#include <winrt/Windows.UI.Xaml.h>
#include <winrt/Windows.UI.Xaml.Controls.h>
#include <winrt/Windows.UI.Xaml.Controls.Primitives.h>
#include <winrt/Windows.UI.Xaml.Media.h>
#include <winrt/Windows.UI.Xaml.Shapes.h>

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <cwchar>
#include <deque>
#include <mutex>
#include <string>
#include <unordered_map>
#include <vector>

#include "protocol.h"

namespace wf = winrt::Windows::Foundation;
namespace wui = winrt::Windows::UI;
namespace wuc = winrt::Windows::UI::Core;
namespace wux = winrt::Windows::UI::Xaml;
namespace wuxc = winrt::Windows::UI::Xaml::Controls;
namespace wuxcp = winrt::Windows::UI::Xaml::Controls::Primitives;
namespace wuxm = winrt::Windows::UI::Xaml::Media;
namespace wuxs = winrt::Windows::UI::Xaml::Shapes;

namespace {

HMODULE g_hModule = nullptr;
std::atomic<LONG> g_objectCount{ 0 };
std::atomic<bool> g_serverStarted{ false };
std::atomic<bool> g_shuttingDown{ false };
std::atomic<uint32_t> g_watchedHostPid{ 0 };
HANDLE g_watchdogWakeEvent = nullptr;

std::mutex g_logMutex;
bool g_logInitialized = false;

void LogMsg(const char* fmt, ...) {
    try {
        std::lock_guard<std::mutex> lock(g_logMutex);
        PWSTR appData = nullptr;
        if (FAILED(SHGetKnownFolderPath(FOLDERID_RoamingAppData, 0, nullptr, &appData)) || !appData) {
            return;
        }
        std::wstring dir(appData);
        CoTaskMemFree(appData);
        dir += L"\\Papyrus";
        CreateDirectoryW(dir.c_str(), nullptr);
        std::wstring path = dir + L"\\taskbar-tap.log";

        if (!g_logInitialized) {
            g_logInitialized = true;
            FILE* trunc = nullptr;
            if (_wfopen_s(&trunc, path.c_str(), L"w") == 0 && trunc) {
                fprintf(trunc, "[papyrus-tap v4] initialized\n");
                fclose(trunc);
            }
        }

        FILE* f = nullptr;
        if (_wfopen_s(&f, path.c_str(), L"a") == 0 && f) {
            SYSTEMTIME st{};
            GetLocalTime(&st);
            fprintf(f, "[%02u:%02u:%02u.%03u] ", st.wHour, st.wMinute, st.wSecond, st.wMilliseconds);
            va_list args;
            va_start(args, fmt);
            vfprintf(f, fmt, args);
            va_end(args);
            fprintf(f, "\n");
            fclose(f);
        }
    } catch (...) {
    }
}

struct SavedElementState {
    winrt::weak_ref<wux::UIElement> element;
    wux::Visibility visibility = wux::Visibility::Visible;
    double opacity = 1.0;

    bool hasFill = false;
    wuxm::Brush origFill{ nullptr };

    bool hasStroke = false;
    wuxm::Brush origStroke{ nullptr };

    bool hasBg = false;
    wuxm::Brush origBg{ nullptr };

    bool hasBorderBrush = false;
    wuxm::Brush origBorderBrush{ nullptr };
    wux::Thickness origBorderThick{};
};

struct FrameState {
    InstanceHandle handle = 0;
    winrt::weak_ref<wux::FrameworkElement> frame;
    bool explicitlySecondary = false;
    bool isSecondary = false;

    bool hasSavedOriginals = false;
    std::vector<SavedElementState> savedBackgrounds;
    std::vector<SavedElementState> savedFills;
    std::vector<SavedElementState> savedStrokes;

    bool hasSavedMargin = false;
    winrt::weak_ref<wux::FrameworkElement> marginTarget;
    wux::Thickness origRootMargin{};

    bool hasSavedRepeaterTransform = false;
    winrt::weak_ref<wux::FrameworkElement> transformRepeater;
    wuxm::Transform origRepeaterTransform{ nullptr };

    struct CompactBaseline {
        bool valid = false;
        double frameW = 0.0;
        double dockLeft = 0.0;
        double dockRight = 0.0;
        double trayLeft = 0.0;
        double trayRight = 0.0;
        double widgetsRight = 0.0;
        bool hasTray = false;
        bool hasWidgets = false;
        bool trayInsideRepeater = false;
    } compactBaseline{};

    winrt::weak_ref<wuxc::Canvas> overlayCanvas;
    winrt::weak_ref<wuxc::Border> compactPill;
    winrt::weak_ref<wuxc::Border> dockPill;
    winrt::weak_ref<wuxc::Border> trayPill;
    winrt::weak_ref<wuxc::Border> widgetsPill;

    double lastDockLeft = -1.0;
    double lastDockWidth = -1.0;
    double lastTrayLeft = -1.0;
    double lastTrayWidth = -1.0;
    double lastWidgetsLeft = -1.0;
    double lastWidgetsWidth = -1.0;
    double lastHostW = -1.0;
    double lastHostH = -1.0;
    double lastCompactSide = -1.0;
    double lastRepeaterShift = 0.0;
    bool lastMerged = false;

    winrt::weak_ref<wux::FrameworkElement> hookedHost;
    winrt::event_token hostSizeToken{};
    winrt::weak_ref<wux::FrameworkElement> hookedRepeater;
    winrt::event_token repeaterSizeToken{};
    winrt::weak_ref<wux::FrameworkElement> hookedTray;
    winrt::event_token traySizeToken{};
    winrt::weak_ref<wux::FrameworkElement> hookedLayoutTarget;
    winrt::event_token layoutUpdatedToken{};
    winrt::weak_ref<wux::FrameworkElement> hookedFrame;
    winrt::event_token frameSizeToken{};

    std::atomic<bool> dispatchPending{ false };
    uint32_t lastLoggedSig = 0;
    uint32_t lastLoggedBoundsSig = 0;
};

struct ChromeScanResult {
    wux::FrameworkElement rootGrid{ nullptr };
    wux::FrameworkElement repeater{ nullptr };
    wux::FrameworkElement trayGrid{ nullptr };
    bool hasPrimaryIndicators = false;
    std::vector<wux::UIElement> backgrounds;
    std::vector<wux::UIElement> fills;
    std::vector<wux::UIElement> strokes;
};

enum class ItemKind {
    App,
    Tray,
    Widgets,
};

struct Span1D {
    double left = 0.0;
    double right = 0.0;
    double width() const { return right - left; }
    double center() const { return (left + right) * 0.5; }
};

struct MeasuredItem {
    double left = 0.0;
    double right = 0.0;
    ItemKind kind = ItemKind::App;
    bool insideRepeater = false;
};

struct ItemLayoutMetrics {
    bool hasDock = false;
    Span1D dock{};
    bool hasTray = false;
    Span1D tray{};
    bool hasWidgets = false;
    Span1D widgets{};
    bool trayInsideRepeater = false;
    size_t itemCount = 0;
};

std::mutex g_stateMutex;
TaskbarConfigPacket g_currentConfig{};
bool g_hasActiveConfig = false;
std::unordered_map<InstanceHandle, std::shared_ptr<FrameState>> g_frames;

uint8_t ClampU8(int v, int lo, int hi) {
    return static_cast<uint8_t>(std::max(lo, std::min(hi, v)));
}

bool StartsWithPapyrus(const wchar_t* s) {
    return s && wcsncmp(s, L"Papyrus", 7) == 0;
}

bool IsItemsRepeaterElement(const wux::FrameworkElement& fe, const wchar_t* clsName) {
    if (fe && fe.Name() == L"TaskbarFrameRepeater") return true;
    if (clsName && wcsstr(clsName, L"ItemsRepeater") != nullptr) return true;
    return false;
}

bool ContainsUIElement(const std::vector<wux::UIElement>& list, const wux::UIElement& target) {
    if (!target) return true;
    for (const auto& item : list) {
        if (item == target) return true;
    }
    return false;
}

wux::DependencyObject FindSearchRoot(const wux::FrameworkElement& frame) {
    wux::DependencyObject searchRoot = frame;
    try {
        double frameH = frame.ActualHeight();
        if (frameH <= 1.0) frameH = 48.0;
        wux::DependencyObject cur = frame;
        for (int depth = 0; depth < 4; ++depth) {
            auto p = wuxm::VisualTreeHelper::GetParent(cur);
            if (!p) break;
            if (auto pFe = p.try_as<wux::FrameworkElement>()) {
                double ph = pFe.ActualHeight();
                if (ph <= 0.0 || ph <= frameH + 28.0) {
                    searchRoot = p;
                    cur = p;
                    continue;
                }
                break;
            }
            searchRoot = p;
            cur = p;
        }
    } catch (...) {
    }
    return searchRoot;
}

void CollectChromeElements(
    const wux::FrameworkElement& frame,
    double fullW,
    ChromeScanResult& out
) {
    out = ChromeScanResult{};
    if (!frame) return;

    auto searchRoot = FindSearchRoot(frame);
    try {
        std::deque<wux::DependencyObject> q;
        q.push_back(searchRoot);
        int visited = 0;

        while (!q.empty() && visited < 2048) {
            auto cur = q.front();
            q.pop_front();
            ++visited;

            auto fe = cur.try_as<wux::FrameworkElement>();
            auto cls = winrt::get_class_name(cur);
            const wchar_t* clsStr = cls.c_str();
            const wchar_t* nameStr = nullptr;
            winrt::hstring nm;
            if (fe) {
                nm = fe.Name();
                nameStr = nm.c_str();
                if (StartsWithPapyrus(nameStr)) {
                    continue;
                }
            }

            if (fe && !out.rootGrid && nameStr && wcscmp(nameStr, L"RootGrid") == 0) {
                out.rootGrid = fe;
            }
            if (fe && !out.repeater && nameStr && wcscmp(nameStr, L"TaskbarFrameRepeater") == 0) {
                out.repeater = fe;
            }
            if (fe && !out.repeater && clsStr && wcsstr(clsStr, L"ItemsRepeater") != nullptr) {
                out.repeater = fe;
            }
            if (fe && nameStr && wcscmp(nameStr, L"SystemTrayFrameGrid") == 0) {
                out.trayGrid = fe;
            } else if (fe && !out.trayGrid && clsStr && wcscmp(clsStr, L"SystemTray.SystemTrayFrame") == 0) {
                out.trayGrid = fe;
            }

            if ((nameStr && (wcsstr(nameStr, L"NotificationArea") != nullptr ||
                             wcsstr(nameStr, L"ControlCenter") != nullptr ||
                             wcsstr(nameStr, L"ShowDesktop") != nullptr ||
                             wcsstr(nameStr, L"NotifyIcon") != nullptr)) ||
                (clsStr && (wcsstr(clsStr, L"NotificationAreaIcons") != nullptr ||
                            wcsstr(clsStr, L"ControlCenterButton") != nullptr ||
                            wcsstr(clsStr, L"OmniButton") != nullptr ||
                            wcsstr(clsStr, L"ShowDesktopButton") != nullptr ||
                            wcsstr(clsStr, L"NotifyIcon") != nullptr))) {
                out.hasPrimaryIndicators = true;
            }

            if (auto uie = cur.try_as<wux::UIElement>()) {
                if (clsStr && wcscmp(clsStr, L"Taskbar.TaskbarBackground") == 0) {
                    if (!ContainsUIElement(out.backgrounds, uie)) {
                        out.backgrounds.push_back(uie);
                    }
                }
                if (nameStr && wcscmp(nameStr, L"BackgroundFill") == 0) {
                    if (!ContainsUIElement(out.fills, uie)) {
                        out.fills.push_back(uie);
                    }
                }
                bool isStrokeName = nameStr && (
                    wcscmp(nameStr, L"BackgroundStroke") == 0 ||
                    wcscmp(nameStr, L"TopBorder") == 0 ||
                    wcscmp(nameStr, L"TopLine") == 0
                );
                bool isThinHairline = false;
                if (fe && (cur.try_as<wuxs::Shape>() || cur.try_as<wuxc::Border>())) {
                    double ah = fe.ActualHeight();
                    double aw = fe.ActualWidth();
                    if (ah > 0.0 && ah <= 2.5 && aw >= std::max(120.0, fullW * 0.35)) {
                        isThinHairline = true;
                    }
                }
                if (isStrokeName || isThinHairline) {
                    if (!ContainsUIElement(out.strokes, uie)) {
                        out.strokes.push_back(uie);
                    }
                }
            }

            if (IsItemsRepeaterElement(fe, clsStr)) {
                continue;
            }

            int count = wuxm::VisualTreeHelper::GetChildrenCount(cur);
            for (int i = 0; i < count; ++i) {
                auto child = wuxm::VisualTreeHelper::GetChild(cur, i);
                if (child) q.push_back(child);
            }
        }
    } catch (...) {
    }
}

bool MeasureRelativeRect(
    const wux::FrameworkElement& el,
    const wux::FrameworkElement& relativeTo,
    wf::Rect& outRect
) {
    if (!el || !relativeTo) return false;
    try {
        if (el.Visibility() != wux::Visibility::Visible) return false;
        if (el.Opacity() <= 0.01) return false;
        double w = el.ActualWidth();
        double h = el.ActualHeight();
        if (w <= 1.0 || h <= 1.0) return false;
        auto xform = el.TransformToVisual(relativeTo);
        outRect = xform.TransformBounds(wf::Rect{ 0.0f, 0.0f, static_cast<float>(w), static_cast<float>(h) });
        return std::isfinite(outRect.X) && std::isfinite(outRect.Width) && outRect.Width > 1.0f;
    } catch (...) {
        return false;
    }
}

bool IsTrayButtonClassOrName(const wchar_t* clsStr, const wchar_t* nameStr) {
    if (clsStr && wcsncmp(clsStr, L"SystemTray.", 11) == 0) {
        if (wcscmp(clsStr, L"SystemTray.SystemTrayFrame") == 0) return false;
        if (wcsstr(clsStr, L"Button") != nullptr ||
            wcsstr(clsStr, L"IconView") != nullptr ||
            wcsstr(clsStr, L"NotifyIcon") != nullptr ||
            wcsstr(clsStr, L"Chevron") != nullptr ||
            wcsstr(clsStr, L"DateTime") != nullptr ||
            wcsstr(clsStr, L"Clock") != nullptr ||
            wcsstr(clsStr, L"ShowDesktop") != nullptr) {
            return true;
        }
    }
    if (nameStr && (wcscmp(nameStr, L"SystemTrayIcon") == 0 ||
                    wcsstr(nameStr, L"ShowDesktop") != nullptr ||
                    wcsstr(nameStr, L"NotifyIcon") != nullptr ||
                    wcsstr(nameStr, L"ControlCenter") != nullptr ||
                    wcsstr(nameStr, L"DateTime") != nullptr ||
                    wcsstr(nameStr, L"ClockButton") != nullptr)) {
        return true;
    }
    return false;
}

bool IsWidgetsClassOrName(const wchar_t* clsStr, const wchar_t* nameStr) {
    if (clsStr && wcsstr(clsStr, L"AugmentedEntryPointButton") != nullptr) return true;
    if (nameStr && (wcscmp(nameStr, L"WidgetsButton") == 0 ||
                    wcsstr(nameStr, L"AugmentedEntryPoint") != nullptr)) {
        return true;
    }
    return false;
}

bool IsAppButtonClassOrName(const wchar_t* clsStr, const wchar_t* nameStr) {
    if (clsStr) {
        if (wcscmp(clsStr, L"Taskbar.TaskListButton") == 0 ||
            wcscmp(clsStr, L"Taskbar.ExperienceToggleButton") == 0 ||
            wcscmp(clsStr, L"Taskbar.SearchBoxButton") == 0 ||
            wcscmp(clsStr, L"Taskbar.OverflowToggleButton") == 0 ||
            wcscmp(clsStr, L"Taskbar.TaskListLabeledButton") == 0) {
            return true;
        }
    }
    if (nameStr && (wcscmp(nameStr, L"StartButton") == 0 ||
                    wcscmp(nameStr, L"SearchButton") == 0)) {
        return true;
    }
    return false;
}

bool IsAtomicTaskbarButton(
    const wux::DependencyObject& obj,
    const wux::FrameworkElement& fe,
    const wchar_t* clsStr,
    const wchar_t* nameStr,
    int childCount,
    double fullW,
    ItemKind& outKind
) {
    if (!fe) return false;
    double w = fe.ActualWidth();
    double h = fe.ActualHeight();
    if (w < 6.0 || h < 14.0 || w > std::max(340.0, fullW * 0.42)) {
        return false;
    }

    if (IsWidgetsClassOrName(clsStr, nameStr)) {
        outKind = ItemKind::Widgets;
        return true;
    }
    if (IsTrayButtonClassOrName(clsStr, nameStr)) {
        outKind = ItemKind::Tray;
        return true;
    }
    if (IsAppButtonClassOrName(clsStr, nameStr)) {
        outKind = ItemKind::App;
        return true;
    }

    // Standard XAML ButtonBase buttons (TaskListButton, tray chevron, quick settings, clock, etc.)
    if (obj.try_as<wuxcp::ButtonBase>()) {
        bool underSystemTray = (clsStr && wcsstr(clsStr, L"SystemTray") != nullptr) ||
                               (nameStr && wcsstr(nameStr, L"Tray") != nullptr);
        outKind = underSystemTray ? ItemKind::Tray : ItemKind::App;
        return true;
    }

    // Visual leaf fallback if a build wraps tray text/icon without ButtonBase
    if (childCount == 0 && !(obj.try_as<wuxc::Panel>())) {
        if (nameStr && (wcscmp(nameStr, L"BackgroundFill") == 0 ||
                        wcscmp(nameStr, L"BackgroundStroke") == 0 ||
                        wcsstr(nameStr, L"Border") != nullptr)) {
            return false;
        }
        outKind = ItemKind::App;
        return true;
    }
    return false;
}

std::vector<Span1D> ClusterSpans(std::vector<Span1D>& spans, double gapThreshold) {
    std::vector<Span1D> clusters;
    if (spans.empty()) return clusters;
    std::sort(spans.begin(), spans.end(), [](const Span1D& a, const Span1D& b) {
        if (a.left != b.left) return a.left < b.left;
        return a.right < b.right;
    });

    Span1D cur = spans[0];
    for (size_t i = 1; i < spans.size(); ++i) {
        if (spans[i].left <= cur.right + gapThreshold) {
            cur.right = std::max(cur.right, spans[i].right);
        } else {
            clusters.push_back(cur);
            cur = spans[i];
        }
    }
    clusters.push_back(cur);
    return clusters;
}

struct WalkItemNode {
    wux::DependencyObject obj{ nullptr };
    bool insideRepeater = false;
    bool insideTray = false;
};

void CollectTaskbarItemMetrics(
    const wux::FrameworkElement& frame,
    const wux::FrameworkElement& relativeTo,
    double fullW,
    ItemLayoutMetrics& out
) {
    out = ItemLayoutMetrics{};
    if (!frame || !relativeTo) return;

    std::vector<MeasuredItem> items;
    auto searchRoot = FindSearchRoot(frame);

    try {
        std::deque<WalkItemNode> q;
        q.push_back(WalkItemNode{ searchRoot, false, false });
        int visited = 0;

        while (!q.empty() && visited < 4096) {
            WalkItemNode node = q.front();
            q.pop_front();
            ++visited;

            auto fe = node.obj.try_as<wux::FrameworkElement>();
            auto cls = winrt::get_class_name(node.obj);
            const wchar_t* clsStr = cls.c_str();
            winrt::hstring nm;
            const wchar_t* nameStr = nullptr;

            if (fe) {
                nm = fe.Name();
                nameStr = nm.c_str();
                if (StartsWithPapyrus(nameStr)) continue;
                if (fe.Visibility() != wux::Visibility::Visible || fe.Opacity() <= 0.01) {
                    continue;
                }
            }
            if (clsStr && wcscmp(clsStr, L"Taskbar.TaskbarBackground") == 0) {
                continue;
            }
            if (nameStr && (wcscmp(nameStr, L"BackgroundFill") == 0 ||
                            wcscmp(nameStr, L"BackgroundStroke") == 0)) {
                continue;
            }

            bool inRep = node.insideRepeater || IsItemsRepeaterElement(fe, clsStr);
            bool inTray = node.insideTray ||
                          (nameStr && wcscmp(nameStr, L"SystemTrayFrameGrid") == 0) ||
                          (clsStr && wcsncmp(clsStr, L"SystemTray.", 11) == 0);

            int childCount = wuxm::VisualTreeHelper::GetChildrenCount(node.obj);
            ItemKind kind = ItemKind::App;
            if (IsAtomicTaskbarButton(node.obj, fe, clsStr, nameStr, childCount, fullW, kind)) {
                if (inTray && kind == ItemKind::App) {
                    kind = ItemKind::Tray;
                }
                wf::Rect r{};
                if (MeasureRelativeRect(fe, relativeTo, r)) {
                    double left = static_cast<double>(r.X);
                    double right = static_cast<double>(r.X + r.Width);
                    if (right > 2.0 && left < fullW - 2.0 && left >= -8.0) {
                        MeasuredItem m{};
                        m.left = std::max(0.0, left);
                        m.right = std::min(fullW, right);
                        m.kind = kind;
                        m.insideRepeater = inRep;
                        if (m.right > m.left + 2.0) {
                            items.push_back(m);
                        }
                    }
                }
                continue; // Stop at atomic button; do not collect internal button sub-elements
            }

            for (int i = 0; i < childCount; ++i) {
                auto child = wuxm::VisualTreeHelper::GetChild(node.obj, i);
                if (child) {
                    q.push_back(WalkItemNode{ child, inRep, inTray });
                }
            }
        }
    } catch (...) {
    }

    out.itemCount = items.size();
    if (items.empty()) return;

    std::vector<Span1D> appSpans;
    std::vector<Span1D> traySpans;
    std::vector<Span1D> widgetSpans;

    for (const auto& it : items) {
        Span1D sp{ it.left, it.right };
        if (it.kind == ItemKind::Widgets) {
            widgetSpans.push_back(sp);
        } else if (it.kind == ItemKind::Tray) {
            traySpans.push_back(sp);
            if (it.insideRepeater) out.trayInsideRepeater = true;
        } else {
            appSpans.push_back(sp);
        }
    }

    // Always cluster by horizontal gap (>= 28 DIPs) so even if a tray item landed in `appSpans`,
    // the right-edge tray remains structurally distinct from the center/left app icons!
    auto appClusters = ClusterSpans(appSpans, 28.0);
    auto trayClusters = ClusterSpans(traySpans, 28.0);
    auto widgetClusters = ClusterSpans(widgetSpans, 20.0);

    // If SystemTray items were classified as generic App items (no explicit Tray class match),
    // promote the rightmost gap-separated cluster anchored near the right edge to `trayClusters`.
    if (trayClusters.empty() && appClusters.size() >= 2) {
        const Span1D& rightmost = appClusters.back();
        const Span1D& prev = appClusters[appClusters.size() - 2];
        if (rightmost.right >= fullW - 96.0 && (rightmost.left - prev.right) >= 28.0) {
            bool promotedInsideRep = false;
            for (const auto& it : items) {
                if (it.kind == ItemKind::App &&
                    it.left >= rightmost.left - 0.5 &&
                    it.right <= rightmost.right + 0.5 &&
                    it.insideRepeater) {
                    promotedInsideRep = true;
                    break;
                }
            }
            trayClusters.push_back(rightmost);
            appClusters.pop_back();
            out.trayInsideRepeater = promotedInsideRep;
        }
    }

    // If a standalone left widget sits >= 28 DIPs left of main apps and was classified as App, promote it.
    if (widgetClusters.empty() && appClusters.size() >= 2) {
        const Span1D& leftmost = appClusters.front();
        const Span1D& next = appClusters[1];
        if (leftmost.left <= 64.0 && leftmost.width() <= 140.0 && (next.left - leftmost.right) >= 28.0) {
            widgetClusters.push_back(leftmost);
            appClusters.erase(appClusters.begin());
        }
    }

    if (!appClusters.empty()) {
        // Choose the widest app cluster as the main taskbar dock
        size_t bestIdx = 0;
        for (size_t i = 1; i < appClusters.size(); ++i) {
            if (appClusters[i].width() > appClusters[bestIdx].width()) {
                bestIdx = i;
            }
        }
        out.hasDock = true;
        out.dock = appClusters[bestIdx];
    }

    if (!trayClusters.empty()) {
        Span1D u = trayClusters[0];
        for (size_t i = 1; i < trayClusters.size(); ++i) {
            u.left = std::min(u.left, trayClusters[i].left);
            u.right = std::max(u.right, trayClusters[i].right);
        }
        out.hasTray = true;
        out.tray = u;
    }

    if (!widgetClusters.empty()) {
        Span1D w = widgetClusters[0];
        for (size_t i = 1; i < widgetClusters.size(); ++i) {
            w.left = std::min(w.left, widgetClusters[i].left);
            w.right = std::max(w.right, widgetClusters[i].right);
        }
        out.hasWidgets = true;
        out.widgets = w;
    }
}

SavedElementState CaptureElementState(const wux::UIElement& el) {
    SavedElementState st;
    st.element = winrt::make_weak(el);
    try {
        st.visibility = el.Visibility();
        st.opacity = el.Opacity();
        if (auto sh = el.try_as<wuxs::Shape>()) {
            st.hasFill = true;
            st.origFill = sh.Fill();
            st.hasStroke = true;
            st.origStroke = sh.Stroke();
        }
        if (auto b = el.try_as<wuxc::Border>()) {
            st.hasBg = true;
            st.origBg = b.Background();
            st.hasBorderBrush = true;
            st.origBorderBrush = b.BorderBrush();
            st.origBorderThick = b.BorderThickness();
        } else if (auto p = el.try_as<wuxc::Panel>()) {
            st.hasBg = true;
            st.origBg = p.Background();
        } else if (auto c = el.try_as<wuxc::Control>()) {
            st.hasBg = true;
            st.origBg = c.Background();
            st.hasBorderBrush = true;
            st.origBorderBrush = c.BorderBrush();
            st.origBorderThick = c.BorderThickness();
        }
    } catch (...) {
    }
    return st;
}

void RestoreSavedElementList(std::vector<SavedElementState>& list) {
    for (auto& st : list) {
        auto el = st.element.get();
        if (!el) continue;
        try {
            el.Visibility(st.visibility);
            el.Opacity(st.opacity);
            if (st.hasFill) {
                if (auto sh = el.try_as<wuxs::Shape>()) sh.Fill(st.origFill);
            }
            if (st.hasStroke) {
                if (auto sh = el.try_as<wuxs::Shape>()) sh.Stroke(st.origStroke);
            }
            if (st.hasBg) {
                if (auto b = el.try_as<wuxc::Border>()) b.Background(st.origBg);
                else if (auto p = el.try_as<wuxc::Panel>()) p.Background(st.origBg);
                else if (auto c = el.try_as<wuxc::Control>()) c.Background(st.origBg);
            }
            if (st.hasBorderBrush) {
                if (auto b = el.try_as<wuxc::Border>()) {
                    b.BorderBrush(st.origBorderBrush);
                    b.BorderThickness(st.origBorderThick);
                } else if (auto c = el.try_as<wuxc::Control>()) {
                    c.BorderBrush(st.origBorderBrush);
                    c.BorderThickness(st.origBorderThick);
                }
            }
        } catch (...) {
        }
    }
    list.clear();
}

void SaveMissingElements(
    std::vector<SavedElementState>& saved,
    const std::vector<wux::UIElement>& found
) {
    for (const auto& el : found) {
        if (!el) continue;
        bool already = false;
        for (const auto& existing : saved) {
            if (auto cur = existing.element.get()) {
                if (cur == el) {
                    already = true;
                    break;
                }
            }
        }
        if (!already) {
            saved.push_back(CaptureElementState(el));
        }
    }
}

void ForceHideElement(const wux::UIElement& el) {
    if (!el) return;
    try {
        el.Visibility(wux::Visibility::Collapsed);
        el.Opacity(0.0);
        auto transp = wuxm::SolidColorBrush(wui::Colors::Transparent());
        if (auto sh = el.try_as<wuxs::Shape>()) {
            sh.Fill(transp);
            sh.Stroke(transp);
        } else if (auto b = el.try_as<wuxc::Border>()) {
            b.Background(transp);
            b.BorderBrush(transp);
            b.BorderThickness(wux::Thickness{ 0, 0, 0, 0 });
        } else if (auto p = el.try_as<wuxc::Panel>()) {
            p.Background(transp);
        } else if (auto c = el.try_as<wuxc::Control>()) {
            c.Background(transp);
            c.BorderBrush(transp);
            c.BorderThickness(wux::Thickness{ 0, 0, 0, 0 });
        }
    } catch (...) {
    }
}

void ApplyStrokeBrushElement(const wux::UIElement& el, const wuxm::Brush& brush) {
    if (!el) return;
    try {
        el.Visibility(wux::Visibility::Visible);
        el.Opacity(1.0);
        if (auto sh = el.try_as<wuxs::Shape>()) sh.Fill(brush);
        else if (auto b = el.try_as<wuxc::Border>()) b.Background(brush);
        else if (auto p = el.try_as<wuxc::Panel>()) p.Background(brush);
        else if (auto c = el.try_as<wuxc::Control>()) c.Background(brush);
    } catch (...) {
    }
}

wuxc::Panel FindHostPanel(const wux::FrameworkElement& frame, const ChromeScanResult& scan) {
    if (scan.rootGrid) {
        if (auto p = scan.rootGrid.try_as<wuxc::Panel>()) return p;
    }
    if (auto p = frame.try_as<wuxc::Panel>()) return p;
    try {
        auto walk = wuxm::VisualTreeHelper::GetParent(frame);
        if (auto p = walk.try_as<wuxc::Panel>()) return p;
    } catch (...) {
    }
    return nullptr;
}

wuxm::Brush BuildCustomBrush(
    const TaskbarConfigPacket& cfg,
    uint8_t style,
    wux::ElementTheme theme,
    bool floatingFallbackForDefault
) {
    if (style == PAPYRUS_STYLE_TRANSPARENT) {
        return wuxm::SolidColorBrush(wui::Colors::Transparent());
    }

    if (style == PAPYRUS_STYLE_DEFAULT) {
        if (!floatingFallbackForDefault) return nullptr;
        bool isDark = (theme != wux::ElementTheme::Light);
        uint8_t base = isDark ? 28 : 244;
        wuxm::AcrylicBrush ab;
        ab.BackgroundSource(wuxm::AcrylicBackgroundSource::HostBackdrop);
        ab.TintColor(wui::ColorHelper::FromArgb(255, base, base, base));
        ab.TintOpacity(isDark ? 0.72 : 0.78);
        ab.TintLuminosityOpacity(wf::IReference<double>(isDark ? 0.70 : 0.85));
        ab.FallbackColor(wui::ColorHelper::FromArgb(225, base, base, base));
        return ab;
    }

    if (style == PAPYRUS_STYLE_SOLID) {
        return wuxm::SolidColorBrush(
            wui::ColorHelper::FromArgb(cfg.opacity, cfg.tint_r, cfg.tint_g, cfg.tint_b)
        );
    }

    double opacityNorm = static_cast<double>(cfg.opacity) / 255.0;
    if (style == PAPYRUS_STYLE_ACRYLIC) {
        wuxm::AcrylicBrush ab;
        ab.BackgroundSource(wuxm::AcrylicBackgroundSource::HostBackdrop);
        ab.TintColor(wui::ColorHelper::FromArgb(255, cfg.tint_r, cfg.tint_g, cfg.tint_b));
        ab.TintOpacity(opacityNorm);
        ab.TintLuminosityOpacity(wf::IReference<double>(0.65));
        uint8_t fbAlpha = std::max<uint8_t>(cfg.opacity, 180);
        ab.FallbackColor(wui::ColorHelper::FromArgb(fbAlpha, cfg.tint_r, cfg.tint_g, cfg.tint_b));
        return ab;
    }

    wuxm::AcrylicBrush ab;
    ab.BackgroundSource(wuxm::AcrylicBackgroundSource::HostBackdrop);
    ab.TintColor(wui::ColorHelper::FromArgb(255, cfg.tint_r, cfg.tint_g, cfg.tint_b));
    ab.TintOpacity(std::max(0.02, opacityNorm * 0.45));
    ab.TintLuminosityOpacity(wf::IReference<double>(0.12));
    uint8_t fbAlpha = std::max<uint8_t>(cfg.opacity, 120);
    ab.FallbackColor(wui::ColorHelper::FromArgb(fbAlpha, cfg.tint_r, cfg.tint_g, cfg.tint_b));
    return ab;
}

wuxm::Brush BuildBorderBrush(const TaskbarConfigPacket& cfg, uint8_t style, wux::ElementTheme theme) {
    bool isLight = false;
    if (style == PAPYRUS_STYLE_DEFAULT || style == PAPYRUS_STYLE_TRANSPARENT) {
        isLight = (theme == wux::ElementTheme::Light);
    } else {
        double lum = (0.299 * cfg.tint_r + 0.587 * cfg.tint_g + 0.114 * cfg.tint_b) / 255.0;
        isLight = (lum > 0.6) && (cfg.opacity > 60);
    }
    if (isLight) {
        return wuxm::SolidColorBrush(wui::ColorHelper::FromArgb(30, 0, 0, 0));
    }
    return wuxm::SolidColorBrush(wui::ColorHelper::FromArgb(34, 255, 255, 255));
}

void ClearOverlay(FrameState& st, const wuxc::Panel& host) {
    auto canvas = st.overlayCanvas.get();
    if (canvas) {
        try {
            canvas.Children().Clear();
            if (host) {
                auto children = host.Children();
                uint32_t idx = 0;
                if (children.IndexOf(canvas, idx)) {
                    children.RemoveAt(idx);
                }
            }
        } catch (...) {
        }
    }
    st.overlayCanvas = nullptr;
    st.compactPill = nullptr;
    st.dockPill = nullptr;
    st.trayPill = nullptr;
    st.widgetsPill = nullptr;
}

wuxc::Canvas EnsureOverlayCanvas(FrameState& st, const wuxc::Panel& host) {
    auto canvas = st.overlayCanvas.get();
    if (canvas) {
        try {
            auto children = host.Children();
            uint32_t idx = 0;
            if (!children.IndexOf(canvas, idx)) {
                children.InsertAt(0, canvas);
            }
            return canvas;
        } catch (...) {
            canvas = nullptr;
        }
    }

    wuxc::Canvas created;
    created.Name(L"PapyrusOverlayCanvas");
    created.IsHitTestVisible(false);
    created.HorizontalAlignment(wux::HorizontalAlignment::Stretch);
    created.VerticalAlignment(wux::VerticalAlignment::Stretch);
    if (host.try_as<wuxc::Grid>()) {
        wuxc::Grid::SetColumn(created, 0);
        wuxc::Grid::SetRow(created, 0);
        wuxc::Grid::SetColumnSpan(created, 99);
        wuxc::Grid::SetRowSpan(created, 99);
    }
    host.Children().InsertAt(0, created);
    st.overlayCanvas = winrt::make_weak(created);
    return created;
}

wuxc::Border EnsurePillInCanvas(
    const wuxc::Canvas& canvas,
    winrt::weak_ref<wuxc::Border>& pillWeak,
    const wchar_t* name
) {
    auto pill = pillWeak.get();
    if (pill) {
        try {
            auto children = canvas.Children();
            uint32_t idx = 0;
            if (!children.IndexOf(pill, idx)) {
                children.Append(pill);
            }
            return pill;
        } catch (...) {
            pill = nullptr;
        }
    }

    wuxc::Border created;
    created.Name(name);
    created.IsHitTestVisible(false);
    created.HorizontalAlignment(wux::HorizontalAlignment::Left);
    created.VerticalAlignment(wux::VerticalAlignment::Top);
    canvas.Children().Append(created);
    pillWeak = winrt::make_weak(created);
    return created;
}

void RemovePillFromCanvas(const wuxc::Canvas& canvas, winrt::weak_ref<wuxc::Border>& pillWeak) {
    auto pill = pillWeak.get();
    if (!pill) {
        pillWeak = nullptr;
        return;
    }
    try {
        if (canvas) {
            auto children = canvas.Children();
            uint32_t idx = 0;
            if (children.IndexOf(pill, idx)) {
                children.RemoveAt(idx);
            }
        }
    } catch (...) {
    }
    pillWeak = nullptr;
}

void UnhookLayoutEvents(FrameState& st) {
    try {
        if (auto h = st.hookedHost.get()) {
            if (st.hostSizeToken.value) h.SizeChanged(st.hostSizeToken);
        }
    } catch (...) {}
    st.hookedHost = nullptr;
    st.hostSizeToken = {};

    try {
        if (auto r = st.hookedRepeater.get()) {
            if (st.repeaterSizeToken.value) r.SizeChanged(st.repeaterSizeToken);
        }
    } catch (...) {}
    st.hookedRepeater = nullptr;
    st.repeaterSizeToken = {};

    try {
        if (auto t = st.hookedTray.get()) {
            if (st.traySizeToken.value) t.SizeChanged(st.traySizeToken);
        }
    } catch (...) {}
    st.hookedTray = nullptr;
    st.traySizeToken = {};

    try {
        if (auto l = st.hookedLayoutTarget.get()) {
            if (st.layoutUpdatedToken.value) l.LayoutUpdated(st.layoutUpdatedToken);
        }
    } catch (...) {}
    st.hookedLayoutTarget = nullptr;
    st.layoutUpdatedToken = {};

    try {
        if (auto f = st.hookedFrame.get()) {
            if (st.frameSizeToken.value) f.SizeChanged(st.frameSizeToken);
        }
    } catch (...) {}
    st.hookedFrame = nullptr;
    st.frameSizeToken = {};
}

bool RestoreCompactState(FrameState& st) {
    bool changed = false;
    st.compactBaseline = FrameState::CompactBaseline{};
    if (st.hasSavedRepeaterTransform) {
        if (auto rep = st.transformRepeater.get()) {
            try {
                rep.RenderTransform(st.origRepeaterTransform);
                changed = true;
            } catch (...) {}
        }
        st.hasSavedRepeaterTransform = false;
        st.transformRepeater = nullptr;
        st.origRepeaterTransform = nullptr;
        st.lastRepeaterShift = 0.0;
    }
    if (st.hasSavedMargin) {
        if (auto target = st.marginTarget.get()) {
            try {
                target.Margin(st.origRootMargin);
                changed = true;
            } catch (...) {}
        }
        st.hasSavedMargin = false;
        st.marginTarget = nullptr;
        st.lastCompactSide = -1.0;
    }
    return changed;
}

void RestoreFrameUI(const std::shared_ptr<FrameState>& st) {
    if (!st) return;
    auto frame = st->frame.get();
    if (!frame) return;

    try {
        UnhookLayoutEvents(*st);
        RestoreCompactState(*st);

        ChromeScanResult scan;
        CollectChromeElements(frame, frame.ActualWidth(), scan);
        auto host = FindHostPanel(frame, scan);
        ClearOverlay(*st, host);

        if (st->hasSavedOriginals) {
            RestoreSavedElementList(st->savedBackgrounds);
            RestoreSavedElementList(st->savedFills);
            RestoreSavedElementList(st->savedStrokes);
            st->hasSavedOriginals = false;
        }
        st->lastDockLeft = -1.0;
        st->lastDockWidth = -1.0;
        st->lastTrayLeft = -1.0;
        st->lastTrayWidth = -1.0;
        st->lastWidgetsLeft = -1.0;
        st->lastWidgetsWidth = -1.0;
        st->lastLoggedSig = 0;
        st->lastLoggedBoundsSig = 0;
    } catch (...) {
        LogMsg("Exception inside RestoreFrameUI");
    }
}

void ScheduleFrameUpdate(const std::shared_ptr<FrameState>& st);

int GetPrimaryTrayPhysicalWidth() {
    HWND hwnd = FindWindowW(L"Shell_TrayWnd", nullptr);
    if (!hwnd) return 0;
    RECT rc{};
    if (!GetWindowRect(hwnd, &rc)) return 0;
    return rc.right - rc.left;
}

double GetFrameScale(const wux::FrameworkElement& frame) {
    try {
        if (auto root = frame.XamlRoot()) {
            double s = root.RasterizationScale();
            if (s > 0.25 && s < 6.0) return s;
        }
    } catch (...) {}
    return 1.0;
}

void HookFrameResizeOnly(const std::shared_ptr<FrameState>& st, const wux::FrameworkElement& frame) {
    auto curFrame = st->hookedFrame.get();
    if (frame && (!curFrame || curFrame != frame)) {
        if (curFrame && st->frameSizeToken.value) {
            try { curFrame.SizeChanged(st->frameSizeToken); } catch (...) {}
        }
        std::weak_ptr<FrameState> weakSt = st;
        st->hookedFrame = winrt::make_weak(frame);
        st->frameSizeToken = frame.SizeChanged([weakSt](auto const&, auto const&) {
            if (auto s = weakSt.lock()) {
                s->compactBaseline.valid = false;
                ScheduleFrameUpdate(s);
            }
        });
    }
}

void HookSizeAndLayoutEvents(
    const std::shared_ptr<FrameState>& st,
    const wuxc::Panel& host,
    const wux::FrameworkElement& repeater,
    const wux::FrameworkElement& tray
) {
    auto curHost = st->hookedHost.get();
    auto hostAsFe = host.try_as<wux::FrameworkElement>();
    if (hostAsFe && (!curHost || curHost != hostAsFe)) {
        if (curHost && st->hostSizeToken.value) {
            try { curHost.SizeChanged(st->hostSizeToken); } catch (...) {}
        }
        std::weak_ptr<FrameState> weakSt = st;
        st->hookedHost = winrt::make_weak(hostAsFe);
        st->hostSizeToken = hostAsFe.SizeChanged([weakSt](auto const&, auto const&) {
            if (auto s = weakSt.lock()) ScheduleFrameUpdate(s);
        });
    }

    auto curRep = st->hookedRepeater.get();
    if (repeater && (!curRep || curRep != repeater)) {
        if (curRep && st->repeaterSizeToken.value) {
            try { curRep.SizeChanged(st->repeaterSizeToken); } catch (...) {}
        }
        std::weak_ptr<FrameState> weakSt = st;
        st->hookedRepeater = winrt::make_weak(repeater);
        st->repeaterSizeToken = repeater.SizeChanged([weakSt](auto const&, auto const&) {
            if (auto s = weakSt.lock()) ScheduleFrameUpdate(s);
        });
    }

    auto curTray = st->hookedTray.get();
    if (tray && (!curTray || curTray != tray)) {
        if (curTray && st->traySizeToken.value) {
            try { curTray.SizeChanged(st->traySizeToken); } catch (...) {}
        }
        std::weak_ptr<FrameState> weakSt = st;
        st->hookedTray = winrt::make_weak(tray);
        st->traySizeToken = tray.SizeChanged([weakSt](auto const&, auto const&) {
            if (auto s = weakSt.lock()) ScheduleFrameUpdate(s);
        });
    }

    auto layoutTarget = repeater ? repeater : hostAsFe;
    auto curLayoutTarget = st->hookedLayoutTarget.get();
    if (layoutTarget && (!curLayoutTarget || curLayoutTarget != layoutTarget)) {
        if (curLayoutTarget && st->layoutUpdatedToken.value) {
            try { curLayoutTarget.LayoutUpdated(st->layoutUpdatedToken); } catch (...) {}
        }
        std::weak_ptr<FrameState> weakSt = st;
        st->hookedLayoutTarget = winrt::make_weak(layoutTarget);
        st->layoutUpdatedToken = layoutTarget.LayoutUpdated([weakSt](auto const&, auto const&) {
            auto s = weakSt.lock();
            if (!s) return;
            TaskbarConfigPacket cfg{};
            bool active = false;
            {
                std::lock_guard<std::mutex> lock(g_stateMutex);
                cfg = g_currentConfig;
                active = g_hasActiveConfig;
            }
            if (!active || !cfg.enabled) return;

            auto fr = s->frame.get();
            if (!fr) return;
            auto canvas = s->overlayCanvas.get();
            if (!canvas) return;
            auto canvasFe = canvas.try_as<wux::FrameworkElement>();
            if (!canvasFe) return;

            double hostW = canvasFe.ActualWidth();
            double fullW = fr.ActualWidth();
            if (fullW <= 1.0) fullW = hostW;

            ItemLayoutMetrics m{};
            CollectTaskbarItemMetrics(fr, canvasFe, hostW > 1.0 ? hostW : fullW, m);
            double pad = static_cast<double>(ClampU8(cfg.dock_padding, 4, 24));
            bool changed = std::abs(hostW - s->lastHostW) >= 1.0;

            if (m.hasDock) {
                double l = std::max(4.0, m.dock.left - pad);
                double r = std::min(hostW - 4.0, m.dock.right + pad);
                if (std::abs(l - s->lastDockLeft) >= 1.0 || std::abs((r - l) - s->lastDockWidth) >= 1.0) {
                    changed = true;
                }
            }
            if (m.hasTray) {
                double l = std::max(4.0, m.tray.left - pad);
                double r = std::min(hostW - 4.0, m.tray.right + pad);
                if (std::abs(l - s->lastTrayLeft) >= 1.0 || std::abs((r - l) - s->lastTrayWidth) >= 1.0) {
                    changed = true;
                }
            }
            if (changed) {
                ScheduleFrameUpdate(s);
            }
        });
    }
}

void ApplyConfigToFrameUI(const std::shared_ptr<FrameState>& st) {
    if (!st) return;
    auto frame = st->frame.get();
    if (!frame) return;

    TaskbarConfigPacket cfg{};
    bool active = false;
    size_t totalFrames = 0;
    {
        std::lock_guard<std::mutex> lock(g_stateMutex);
        cfg = g_currentConfig;
        active = g_hasActiveConfig;
        totalFrames = g_frames.size();
    }

    try {
        if (!active || !cfg.enabled) {
            RestoreFrameUI(st);
            return;
        }

        double frameW = frame.ActualWidth();
        if (frameW <= 1.0) frameW = 400.0;

        ChromeScanResult scan;
        CollectChromeElements(frame, frameW, scan);

        auto host = FindHostPanel(frame, scan);
        if (!host) return;
        auto hostFe = host.try_as<wux::FrameworkElement>();
        double hostH = hostFe ? hostFe.ActualHeight() : frame.ActualHeight();
        if (hostH <= 1.0) hostH = 48.0;

        double scale = GetFrameScale(frame);
        int physW = static_cast<int>(std::lround(frameW * scale));
        int primaryPhysW = GetPrimaryTrayPhysicalWidth();

        if (st->explicitlySecondary) {
            st->isSecondary = true;
        } else if (totalFrames <= 1) {
            st->isSecondary = false;
        } else if (scan.hasPrimaryIndicators) {
            st->isSecondary = false;
        } else if (primaryPhysW > 0 && std::abs(physW - primaryPhysW) <= 4) {
            st->isSecondary = false;
        } else {
            st->isSecondary = true;
        }

        if (st->isSecondary && !cfg.apply_secondary) {
            RestoreFrameUI(st);
            return;
        }

        uint8_t effectiveStyle = cfg.style;
        uint8_t effectiveLayout = cfg.layout;
        bool isMonMax = st->isSecondary ? (cfg.secondary_maximized != 0) : (cfg.primary_maximized != 0);
        if (cfg.maximized_override && isMonMax) {
            effectiveStyle = cfg.maximized_style;
            if (cfg.maximized_full_width) {
                effectiveLayout = PAPYRUS_LAYOUT_FULL_WIDTH;
            }
        }

        uint32_t sig = (static_cast<uint32_t>(effectiveStyle) << 16)
            | (static_cast<uint32_t>(effectiveLayout) << 8)
            | (static_cast<uint32_t>(st->isSecondary) << 4)
            | (static_cast<uint32_t>(cfg.show_border) << 1)
            | (static_cast<uint32_t>(isMonMax));
        if (sig != st->lastLoggedSig) {
            st->lastLoggedSig = sig;
            LogMsg(
                "Apply frame=%llu secondary=%d max=%d style=%u layout=%u fullW=%.0f scale=%.2f physW=%d primaryPhysW=%d bgs=%zu fills=%zu strokes=%zu",
                static_cast<unsigned long long>(st->handle),
                st->isSecondary ? 1 : 0,
                isMonMax ? 1 : 0,
                effectiveStyle,
                effectiveLayout,
                frameW,
                scale,
                physW,
                primaryPhysW,
                scan.backgrounds.size(),
                scan.fills.size(),
                scan.strokes.size()
            );
        }

        SaveMissingElements(st->savedBackgrounds, scan.backgrounds);
        SaveMissingElements(st->savedFills, scan.fills);
        SaveMissingElements(st->savedStrokes, scan.strokes);
        st->hasSavedOriginals = true;

        auto theme = frame.ActualTheme();
        bool floating = (effectiveLayout != PAPYRUS_LAYOUT_FULL_WIDTH);
        auto brush = BuildCustomBrush(cfg, effectiveStyle, theme, floating);
        auto borderBrush = BuildBorderBrush(cfg, effectiveStyle, theme);

        if (effectiveLayout == PAPYRUS_LAYOUT_FULL_WIDTH) {
            UnhookLayoutEvents(*st);
            RestoreCompactState(*st);
            ClearOverlay(*st, host);

            for (const auto& savedBg : st->savedBackgrounds) {
                if (auto el = savedBg.element.get()) {
                    try {
                        el.Visibility(savedBg.visibility);
                        el.Opacity(savedBg.opacity);
                    } catch (...) {}
                }
            }
            for (const auto& savedFill : st->savedFills) {
                if (auto el = savedFill.element.get()) {
                    try {
                        el.Visibility(savedFill.visibility);
                        el.Opacity(savedFill.opacity);
                        if (effectiveStyle == PAPYRUS_STYLE_DEFAULT) {
                            if (savedFill.hasFill) {
                                if (auto sh = el.try_as<wuxs::Shape>()) sh.Fill(savedFill.origFill);
                            }
                        } else if (brush) {
                            if (auto sh = el.try_as<wuxs::Shape>()) sh.Fill(brush);
                            else if (auto b = el.try_as<wuxc::Border>()) b.Background(brush);
                            else if (auto p = el.try_as<wuxc::Panel>()) p.Background(brush);
                        }
                    } catch (...) {}
                }
            }

            if (!cfg.show_border) {
                for (const auto& savedStroke : st->savedStrokes) {
                    if (auto el = savedStroke.element.get()) ForceHideElement(el);
                }
            } else {
                for (const auto& savedStroke : st->savedStrokes) {
                    if (auto el = savedStroke.element.get()) {
                        if (effectiveStyle == PAPYRUS_STYLE_DEFAULT) {
                            try {
                                el.Visibility(savedStroke.visibility);
                                el.Opacity(savedStroke.opacity);
                                if (savedStroke.hasFill) {
                                    if (auto sh = el.try_as<wuxs::Shape>()) sh.Fill(savedStroke.origFill);
                                }
                            } catch (...) {}
                        } else if (borderBrush) {
                            ApplyStrokeBrushElement(el, borderBrush);
                        }
                    }
                }
            }
            return;
        }

        // Floating modes: hide ALL native full-width fills, backgrounds & top lines
        for (const auto& savedBg : st->savedBackgrounds) {
            if (auto el = savedBg.element.get()) ForceHideElement(el);
        }
        for (const auto& savedFill : st->savedFills) {
            if (auto el = savedFill.element.get()) ForceHideElement(el);
        }
        for (const auto& savedStroke : st->savedStrokes) {
            if (auto el = savedStroke.element.get()) ForceHideElement(el);
        }

        double bottomMargin = static_cast<double>(ClampU8(cfg.bottom_margin, 0, 12));
        double topMargin = bottomMargin > 0.0 ? std::min(4.0, std::max(2.0, bottomMargin * 0.5)) : 0.0;
        double pillH = std::max(28.0, hostH - topMargin - bottomMargin);
        double maxRadius = pillH * 0.5;
        double radius = std::min(static_cast<double>(cfg.corner_radius), maxRadius);
        wux::CornerRadius cr{ radius, radius, radius, radius };
        wux::Thickness borderThick = cfg.show_border ? wux::Thickness{ 1, 1, 1, 1 } : wux::Thickness{ 0, 0, 0, 0 };

        if (effectiveLayout == PAPYRUS_LAYOUT_COMPACT_BAR) {
            // Never hook LayoutUpdated in CompactBar so margin/shift changes cannot trigger feedback loops.
            UnhookLayoutEvents(*st);

            auto canvas = EnsureOverlayCanvas(*st, host);
            RemovePillFromCanvas(canvas, st->dockPill);
            RemovePillFromCanvas(canvas, st->trayPill);
            RemovePillFromCanvas(canvas, st->widgetsPill);

            // Capture an unshrunk baseline once per CompactBar activation or resolution change
            if (!st->compactBaseline.valid || std::abs(frameW - st->compactBaseline.frameW) >= 2.0) {
                if (st->hasSavedMargin || st->hasSavedRepeaterTransform) {
                    RestoreCompactState(*st);
                    frame.UpdateLayout();
                }

                ItemLayoutMetrics mFrame{};
                CollectTaskbarItemMetrics(frame, frame, frameW, mFrame);

                st->compactBaseline.valid = true;
                st->compactBaseline.frameW = frameW;
                st->compactBaseline.hasTray = mFrame.hasTray;
                st->compactBaseline.hasWidgets = mFrame.hasWidgets;
                st->compactBaseline.trayInsideRepeater = mFrame.trayInsideRepeater;

                if (mFrame.hasDock) {
                    st->compactBaseline.dockLeft = mFrame.dock.left;
                    st->compactBaseline.dockRight = mFrame.dock.right;
                } else {
                    st->compactBaseline.dockLeft = std::max(40.0, (frameW - 240.0) * 0.5);
                    st->compactBaseline.dockRight = std::min(frameW - 140.0, st->compactBaseline.dockLeft + 240.0);
                }
                if (mFrame.hasTray) {
                    st->compactBaseline.trayLeft = mFrame.tray.left;
                    st->compactBaseline.trayRight = mFrame.tray.right;
                } else {
                    st->compactBaseline.trayLeft = frameW - 100.0;
                    st->compactBaseline.trayRight = frameW;
                }
                st->compactBaseline.widgetsRight = mFrame.hasWidgets ? mFrame.widgets.right : 0.0;
            }

            const auto& base = st->compactBaseline;
            double leftGap = base.dockLeft - (base.hasWidgets ? (base.widgetsRight + 12.0) : 0.0);
            leftGap = std::max(0.0, leftGap);
            double rightGap = base.hasTray ? (base.trayLeft - base.dockRight) : (frameW - base.dockRight);
            rightGap = std::max(0.0, rightGap);

            bool canBalance = scan.repeater && !base.trayInsideRepeater && base.hasTray && (leftGap > rightGap + 8.0);
            double maxBalanceShift = canBalance ? ((leftGap - rightGap) * 0.5) : 0.0;
            double effGap = canBalance ? ((leftGap + rightGap) * 0.5) : std::min(leftGap, rightGap);

            // Hard non-overlap limiter: keep >= 48 DIPs breathing room between apps and tray/clock
            constexpr double kMinOuterMargin = 6.0;
            constexpr double kSafetyGap = 48.0;
            double maxSafeSide = std::max(kMinOuterMargin, effGap - kSafetyGap);
            maxSafeSide = std::min(maxSafeSide, std::max(kMinOuterMargin, (leftGap - maxBalanceShift) - 20.0));

            double tightness = static_cast<double>(ClampU8(cfg.side_margin, 0, 100)) / 100.0;
            double desiredSide = kMinOuterMargin + (maxSafeSide - kMinOuterMargin) * tightness;
            desiredSide = std::clamp(desiredSide, kMinOuterMargin, maxSafeSide);

            if (hostFe) {
                if (!st->hasSavedMargin) {
                    st->marginTarget = winrt::make_weak(hostFe);
                    st->origRootMargin = hostFe.Margin();
                    st->hasSavedMargin = true;
                }
                if (std::abs(desiredSide - st->lastCompactSide) >= 0.5) {
                    st->lastCompactSide = desiredSide;
                    hostFe.Margin(wux::Thickness{
                        st->origRootMargin.Left + desiredSide,
                        st->origRootMargin.Top,
                        st->origRootMargin.Right + desiredSide,
                        st->origRootMargin.Bottom
                    });
                }
            }

            // Shift centered app repeater proportionally to equalize left/right inner gaps inside the bar
            double desiredShift = canBalance ? (-maxBalanceShift * tightness) : 0.0;
            if (canBalance && scan.repeater) {
                if (!st->hasSavedRepeaterTransform) {
                    st->transformRepeater = winrt::make_weak(scan.repeater);
                    st->origRepeaterTransform = scan.repeater.RenderTransform();
                    st->hasSavedRepeaterTransform = true;
                }
                if (std::abs(desiredShift - st->lastRepeaterShift) >= 0.5) {
                    st->lastRepeaterShift = desiredShift;
                    wuxm::TranslateTransform tt;
                    tt.X(desiredShift);
                    tt.Y(0.0);
                    scan.repeater.RenderTransform(tt);
                }
            } else if (st->hasSavedRepeaterTransform) {
                if (auto rep = st->transformRepeater.get()) {
                    try { rep.RenderTransform(st->origRepeaterTransform); } catch (...) {}
                }
                st->hasSavedRepeaterTransform = false;
                st->transformRepeater = nullptr;
                st->origRepeaterTransform = nullptr;
                st->lastRepeaterShift = 0.0;
            }

            double barW = std::max(
                120.0,
                frameW - st->origRootMargin.Left - st->origRootMargin.Right - 2.0 * desiredSide
            );
            auto pill = EnsurePillInCanvas(canvas, st->compactPill, L"PapyrusCompactPill");
            pill.Width(barW);
            pill.Height(pillH);
            wuxc::Canvas::SetLeft(pill, 0.0);
            wuxc::Canvas::SetTop(pill, topMargin);
            pill.CornerRadius(cr);
            pill.Background(brush);
            pill.BorderThickness(borderThick);
            pill.BorderBrush(borderBrush);
            pill.Visibility(wux::Visibility::Visible);

            uint32_t bSig = 0x20000000u
                | (static_cast<uint32_t>(std::lround(desiredSide)) << 12)
                | (static_cast<uint32_t>(std::lround(maxSafeSide)) << 4)
                | (canBalance ? 1u : 0u);
            if (bSig != st->lastLoggedBoundsSig) {
                st->lastLoggedBoundsSig = bSig;
                LogMsg(
                    "Compact frame=%llu leftGap=%.0f rightGap=%.0f maxSafeSide=%.0f side=%.0f barW=%.0f shift=%.1f balance=%d",
                    static_cast<unsigned long long>(st->handle),
                    leftGap, rightGap, maxSafeSide, desiredSide, barW, desiredShift,
                    canBalance ? 1 : 0
                );
            }

            st->lastHostW = barW;
            st->lastHostH = hostH;
            HookFrameResizeOnly(st, frame);
            return;
        }

        // PAPYRUS_LAYOUT_SPLIT_DOCK
        if (RestoreCompactState(*st)) {
            st->lastDockLeft = -1.0;
            st->lastTrayLeft = -1.0;
            frame.UpdateLayout();
        }

        double hostW = hostFe ? hostFe.ActualWidth() : frameW;
        if (hostW <= 1.0) hostW = frameW;

        auto canvas = EnsureOverlayCanvas(*st, host);
        auto canvasFe = canvas.try_as<wux::FrameworkElement>();
        RemovePillFromCanvas(canvas, st->compactPill);

        ItemLayoutMetrics m{};
        if (canvasFe) {
            CollectTaskbarItemMetrics(frame, canvasFe, hostW, m);
        }
        double pad = static_cast<double>(ClampU8(cfg.dock_padding, 4, 24));

        if (!m.hasDock) {
            auto pill = EnsurePillInCanvas(canvas, st->dockPill, L"PapyrusDockPill");
            RemovePillFromCanvas(canvas, st->trayPill);
            RemovePillFromCanvas(canvas, st->widgetsPill);
            double fallbackW = std::min(hostW - 16.0, std::max(220.0, hostW * 0.42));
            double fallbackLeft = std::max(8.0, (hostW - fallbackW) * 0.5);
            pill.Width(fallbackW);
            pill.Height(pillH);
            wuxc::Canvas::SetLeft(pill, fallbackLeft);
            wuxc::Canvas::SetTop(pill, topMargin);
            pill.CornerRadius(cr);
            pill.Background(brush);
            pill.BorderThickness(borderThick);
            pill.BorderBrush(borderBrush);
            pill.Visibility(wux::Visibility::Visible);
            HookSizeAndLayoutEvents(st, host, scan.repeater, scan.trayGrid);
            return;
        }

        double dockLeft = std::max(4.0, m.dock.left - pad);
        double dockRight = std::min(hostW - 4.0, m.dock.right + pad);
        if (dockRight - dockLeft < 28.0) {
            dockRight = std::min(hostW - 4.0, dockLeft + 28.0);
        }

        double trayLeft = 0.0;
        double trayRight = 0.0;
        if (m.hasTray) {
            trayLeft = std::max(4.0, m.tray.left - pad);
            trayRight = std::min(hostW - 4.0, m.tray.right + pad);
            if (trayRight - trayLeft < 28.0) {
                trayLeft = std::max(4.0, trayRight - 28.0);
            }
        }

        bool merged = m.hasTray && (dockRight + 6.0 >= trayLeft);
        if (merged) {
            dockLeft = std::min(dockLeft, trayLeft);
            dockRight = std::max(dockRight, trayRight);
        }

        bool separateWidgets = false;
        double wL = 0.0, wR = 0.0;
        if (m.hasWidgets) {
            wL = std::max(4.0, m.widgets.left - pad * 0.75);
            wR = std::min(hostW - 4.0, m.widgets.right + pad * 0.75);
            if (wR + 8.0 < dockLeft) {
                separateWidgets = true;
            } else {
                dockLeft = std::min(dockLeft, wL);
            }
        }

        auto dockPill = EnsurePillInCanvas(canvas, st->dockPill, L"PapyrusDockPill");
        double dockWidth = std::max(28.0, dockRight - dockLeft);
        dockPill.Width(dockWidth);
        dockPill.Height(pillH);
        wuxc::Canvas::SetLeft(dockPill, dockLeft);
        wuxc::Canvas::SetTop(dockPill, topMargin);
        dockPill.CornerRadius(cr);
        dockPill.Background(brush);
        dockPill.BorderThickness(borderThick);
        dockPill.BorderBrush(borderBrush);
        dockPill.Visibility(wux::Visibility::Visible);

        if (m.hasTray && !merged) {
            auto trayPill = EnsurePillInCanvas(canvas, st->trayPill, L"PapyrusTrayPill");
            double trayWidth = std::max(28.0, trayRight - trayLeft);
            trayPill.Width(trayWidth);
            trayPill.Height(pillH);
            wuxc::Canvas::SetLeft(trayPill, trayLeft);
            wuxc::Canvas::SetTop(trayPill, topMargin);
            trayPill.CornerRadius(cr);
            trayPill.Background(BuildCustomBrush(cfg, effectiveStyle, theme, floating));
            trayPill.BorderThickness(borderThick);
            trayPill.BorderBrush(borderBrush);
            trayPill.Visibility(wux::Visibility::Visible);
        } else {
            RemovePillFromCanvas(canvas, st->trayPill);
        }

        if (separateWidgets) {
            auto widgetsPill = EnsurePillInCanvas(canvas, st->widgetsPill, L"PapyrusWidgetsPill");
            widgetsPill.Width(std::max(28.0, wR - wL));
            widgetsPill.Height(pillH);
            wuxc::Canvas::SetLeft(widgetsPill, wL);
            wuxc::Canvas::SetTop(widgetsPill, topMargin);
            widgetsPill.CornerRadius(cr);
            widgetsPill.Background(BuildCustomBrush(cfg, effectiveStyle, theme, floating));
            widgetsPill.BorderThickness(borderThick);
            widgetsPill.BorderBrush(borderBrush);
            widgetsPill.Visibility(wux::Visibility::Visible);
        } else {
            RemovePillFromCanvas(canvas, st->widgetsPill);
        }

        uint32_t bSig = 0x10000000u
            | (static_cast<uint32_t>(std::lround(dockLeft)) << 12)
            | (static_cast<uint32_t>(std::lround(trayLeft)) << 2)
            | (merged ? 1u : 0u);
        if (bSig != st->lastLoggedBoundsSig) {
            st->lastLoggedBoundsSig = bSig;
            LogMsg(
                "SplitDock frame=%llu hostW=%.0f dock=[%.0f..%.0f] tray=[%.0f..%.0f] widgets=%d merged=%d items=%zu",
                static_cast<unsigned long long>(st->handle),
                hostW,
                dockLeft, dockRight,
                m.hasTray ? trayLeft : -1.0, m.hasTray ? trayRight : -1.0,
                separateWidgets ? 1 : 0,
                merged ? 1 : 0,
                m.itemCount
            );
        }

        st->lastDockLeft = dockLeft;
        st->lastDockWidth = dockWidth;
        st->lastTrayLeft = m.hasTray ? trayLeft : -1.0;
        st->lastTrayWidth = m.hasTray ? (trayRight - trayLeft) : -1.0;
        st->lastWidgetsLeft = separateWidgets ? wL : -1.0;
        st->lastWidgetsWidth = separateWidgets ? (wR - wL) : -1.0;
        st->lastHostW = hostW;
        st->lastHostH = hostH;
        st->lastMerged = merged;

        HookSizeAndLayoutEvents(st, host, scan.repeater, scan.trayGrid);
    } catch (...) {
        LogMsg("Exception inside ApplyConfigToFrameUI");
    }
}

void ScheduleFrameUpdate(const std::shared_ptr<FrameState>& st) {
    if (!st) return;
    if (st->dispatchPending.exchange(true)) {
        return;
    }
    auto frame = st->frame.get();
    if (!frame) {
        st->dispatchPending.store(false);
        return;
    }

    try {
        std::weak_ptr<FrameState> weakSt = st;
        auto dispatcher = frame.Dispatcher();
        if (!dispatcher) {
            st->dispatchPending.store(false);
            return;
        }
        auto op = dispatcher.RunAsync(wuc::CoreDispatcherPriority::Normal, [weakSt]() {
            auto s = weakSt.lock();
            if (!s) return;
            s->dispatchPending.store(false);
            ApplyConfigToFrameUI(s);
        });
        (void)op;
    } catch (...) {
        st->dispatchPending.store(false);
        LogMsg("Exception scheduling frame update");
    }
}

void ApplyToAllTrackedFrames() {
    std::vector<std::shared_ptr<FrameState>> snapshot;
    {
        std::lock_guard<std::mutex> lock(g_stateMutex);
        for (auto it = g_frames.begin(); it != g_frames.end();) {
            if (!it->second || !it->second->frame.get()) {
                it = g_frames.erase(it);
            } else {
                snapshot.push_back(it->second);
                ++it;
            }
        }
    }
    for (auto& st : snapshot) {
        ScheduleFrameUpdate(st);
    }
}

void RestoreAllTrackedFrames() {
    {
        std::lock_guard<std::mutex> lock(g_stateMutex);
        g_hasActiveConfig = false;
        g_currentConfig.enabled = 0;
    }
    ApplyToAllTrackedFrames();
}

void CollectFrameCounts(uint32_t& total, uint32_t& primary, uint32_t& secondary) {
    total = 0;
    primary = 0;
    secondary = 0;
    std::lock_guard<std::mutex> lock(g_stateMutex);
    for (auto& kv : g_frames) {
        if (kv.second && kv.second->frame.get()) {
            ++total;
            if (kv.second->isSecondary) ++secondary;
            else ++primary;
        }
    }
}

void UpdateHostPid(uint32_t pid) {
    if (pid == 0 || pid == GetCurrentProcessId()) return;
    uint32_t prev = g_watchedHostPid.exchange(pid);
    if (prev != pid && g_watchdogWakeEvent) {
        SetEvent(g_watchdogWakeEvent);
    }
}

DWORD WINAPI HostWatchdogThread(LPVOID) {
    LogMsg("Host watchdog thread started");
    while (!g_shuttingDown.load()) {
        uint32_t pid = g_watchedHostPid.load();
        if (pid == 0) {
            WaitForSingleObject(g_watchdogWakeEvent, 5000);
            continue;
        }

        HANDLE hProc = OpenProcess(SYNCHRONIZE, FALSE, pid);
        if (!hProc) {
            LogMsg("Host process pid=%u disappeared before OpenProcess; restoring taskbar", pid);
            g_watchedHostPid.compare_exchange_strong(pid, 0);
            RestoreAllTrackedFrames();
            continue;
        }

        HANDLE waits[2] = { hProc, g_watchdogWakeEvent };
        DWORD res = WaitForMultipleObjects(2, waits, FALSE, INFINITE);
        CloseHandle(hProc);

        if (g_shuttingDown.load()) break;

        if (res == WAIT_OBJECT_0) {
            uint32_t current = g_watchedHostPid.load();
            if (current == pid) {
                LogMsg("Papyrus host pid=%u exited; auto-restoring Windows taskbar", pid);
                g_watchedHostPid.compare_exchange_strong(pid, 0);
                RestoreAllTrackedFrames();
            }
        }
    }
    return 0;
}

DWORD WINAPI PipeServerThread(LPVOID) {
    LogMsg("Named pipe server thread started");
    while (!g_shuttingDown.load()) {
        HANDLE hPipe = CreateNamedPipeW(
            PAPYRUS_TASKBAR_PIPE,
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT,
            4,
            sizeof(TaskbarAckPacket),
            sizeof(TaskbarConfigPacket),
            1500,
            nullptr
        );

        if (hPipe == INVALID_HANDLE_VALUE) {
            LogMsg("CreateNamedPipeW failed err=%lu", GetLastError());
            Sleep(500);
            continue;
        }

        BOOL connected = ConnectNamedPipe(hPipe, nullptr)
            ? TRUE
            : (GetLastError() == ERROR_PIPE_CONNECTED);

        bool shouldUnload = false;
        if (connected && !g_shuttingDown.load()) {
            TaskbarConfigPacket req{};
            DWORD bytesRead = 0;
            if (ReadFile(hPipe, &req, sizeof(req), &bytesRead, nullptr) &&
                bytesRead == sizeof(req) &&
                req.magic == PAPYRUS_TASKBAR_MAGIC_REQ &&
                req.version == PAPYRUS_TASKBAR_PROTO_VERSION) {

                if (req.host_pid != 0) {
                    UpdateHostPid(req.host_pid);
                }

                if (req.command == PAPYRUS_CMD_UNLOAD) {
                    RestoreAllTrackedFrames();
                    shouldUnload = true;
                } else if (req.command == PAPYRUS_CMD_RESTORE) {
                    RestoreAllTrackedFrames();
                } else if (req.command == PAPYRUS_CMD_APPLY) {
                    {
                        std::lock_guard<std::mutex> lock(g_stateMutex);
                        g_currentConfig = req;
                        g_hasActiveConfig = (req.enabled != 0);
                    }
                    ApplyToAllTrackedFrames();
                }

                TaskbarAckPacket ack{};
                ack.magic = PAPYRUS_TASKBAR_MAGIC_ACK;
                ack.status = 0;
                CollectFrameCounts(ack.tracked_frames, ack.primary_frames, ack.secondary_frames);
                DWORD bytesWritten = 0;
                WriteFile(hPipe, &ack, sizeof(ack), &bytesWritten, nullptr);
                FlushFileBuffers(hPipe);
            }
        }

        DisconnectNamedPipe(hPipe);
        CloseHandle(hPipe);
        if (shouldUnload) {
            LogMsg("Received UNLOAD command; stopping v4 pipe server");
            g_serverStarted.store(false);
            break;
        }
    }
    return 0;
}

void EnsureBackgroundThreadsStarted() {
    if (!g_serverStarted.exchange(true)) {
        if (!g_watchdogWakeEvent) {
            g_watchdogWakeEvent = CreateEventW(nullptr, FALSE, FALSE, nullptr);
        }
        HANDLE tWatch = CreateThread(nullptr, 0, HostWatchdogThread, nullptr, 0, nullptr);
        if (tWatch) CloseHandle(tWatch);
        HANDLE tPipe = CreateThread(nullptr, 0, PipeServerThread, nullptr, 0, nullptr);
        if (tPipe) CloseHandle(tPipe);
    }
}

bool IsTargetTaskbarFrameType(const wchar_t* typeName) {
    if (!typeName) return false;
    return wcscmp(typeName, L"Taskbar.TaskbarFrame") == 0 ||
           wcscmp(typeName, L"Taskbar.SecondaryTaskbarFrame") == 0;
}

bool IsRelevantTaskbarElement(const VisualElement& el) {
    if (el.Name) {
        if (StartsWithPapyrus(el.Name)) return false;
        if (wcscmp(el.Name, L"BackgroundFill") == 0 ||
            wcscmp(el.Name, L"BackgroundStroke") == 0 ||
            wcscmp(el.Name, L"TaskbarFrameRepeater") == 0 ||
            wcscmp(el.Name, L"SystemTrayFrameGrid") == 0 ||
            wcscmp(el.Name, L"RootGrid") == 0) {
            return true;
        }
    }
    if (el.Type) {
        if (wcscmp(el.Type, L"Taskbar.TaskbarBackground") == 0 ||
            wcscmp(el.Type, L"SystemTray.SystemTrayFrame") == 0) {
            return true;
        }
    }
    return false;
}

class PapyrusTap final : public IObjectWithSite, public IVisualTreeServiceCallback2 {
public:
    PapyrusTap() { g_objectCount.fetch_add(1); }
    ~PapyrusTap() {
        UnhookSite();
        g_objectCount.fetch_sub(1);
    }

    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID riid, void** ppv) override {
        if (!ppv) return E_POINTER;
        *ppv = nullptr;
        if (IsEqualIID(riid, __uuidof(IUnknown)) || IsEqualIID(riid, __uuidof(IObjectWithSite))) {
            *ppv = static_cast<IObjectWithSite*>(this);
        } else if (IsEqualIID(riid, __uuidof(IVisualTreeServiceCallback))) {
            *ppv = static_cast<IVisualTreeServiceCallback*>(this);
        } else if (IsEqualIID(riid, __uuidof(IVisualTreeServiceCallback2))) {
            *ppv = static_cast<IVisualTreeServiceCallback2*>(this);
        } else {
            return E_NOINTERFACE;
        }
        AddRef();
        return S_OK;
    }

    ULONG STDMETHODCALLTYPE AddRef() override {
        return static_cast<ULONG>(m_ref.fetch_add(1) + 1);
    }

    ULONG STDMETHODCALLTYPE Release() override {
        ULONG r = static_cast<ULONG>(m_ref.fetch_sub(1) - 1);
        if (r == 0) delete this;
        return r;
    }

    HRESULT STDMETHODCALLTYPE SetSite(IUnknown* pUnkSite) override {
        try {
            UnhookSite();
            if (!pUnkSite) {
                return S_OK;
            }

            m_site.copy_from(pUnkSite);
            pUnkSite->QueryInterface(IID_PPV_ARGS(m_treeService.put()));
            pUnkSite->QueryInterface(IID_PPV_ARGS(m_diag.put()));

            if (m_diag) {
                BSTR initData = nullptr;
                if (SUCCEEDED(m_diag->GetInitializationData(&initData)) && initData) {
                    const wchar_t* pidTag = wcsstr(initData, L"pid=");
                    if (pidTag) {
                        uint32_t pid = static_cast<uint32_t>(_wtoi(pidTag + 4));
                        if (pid > 0) UpdateHostPid(pid);
                    }
                    SysFreeString(initData);
                }
            }

            EnsureBackgroundThreadsStarted();

            if (m_treeService) {
                HRESULT hr = m_treeService->AdviseVisualTreeChange(this);
                LogMsg("AdviseVisualTreeChange hr=0x%08X", static_cast<unsigned>(hr));
            }
            return S_OK;
        } catch (...) {
            LogMsg("Exception inside SetSite");
            return E_FAIL;
        }
    }

    HRESULT STDMETHODCALLTYPE GetSite(REFIID riid, void** ppvSite) override {
        if (!ppvSite) return E_POINTER;
        *ppvSite = nullptr;
        if (!m_site) return E_FAIL;
        return m_site->QueryInterface(riid, ppvSite);
    }

    HRESULT STDMETHODCALLTYPE OnVisualTreeChange(
        ParentChildRelation relation,
        VisualElement element,
        VisualMutationType mutationType
    ) override {
        (void)relation;
        try {
            if (mutationType == Remove) {
                bool removed = false;
                {
                    std::lock_guard<std::mutex> lock(g_stateMutex);
                    removed = (g_frames.erase(element.Handle) > 0);
                }
                if (removed) {
                    LogMsg("Removed tracked TaskbarFrame handle=%llu", static_cast<unsigned long long>(element.Handle));
                }
                return S_OK;
            }

            if (IsTargetTaskbarFrameType(element.Type) && m_diag) {
                ::IInspectable* rawInsp = nullptr;
                if (SUCCEEDED(m_diag->GetIInspectableFromHandle(element.Handle, &rawInsp)) && rawInsp) {
                    wf::IInspectable insp{ nullptr };
                    winrt::attach_abi(insp, static_cast<void*>(rawInsp));
                    if (auto fe = insp.try_as<wux::FrameworkElement>()) {
                        auto st = std::make_shared<FrameState>();
                        st->handle = element.Handle;
                        st->frame = winrt::make_weak(fe);
                        st->explicitlySecondary = (element.Type && wcsstr(element.Type, L"Secondary") != nullptr);

                        bool applyNow = false;
                        {
                            std::lock_guard<std::mutex> lock(g_stateMutex);
                            g_frames[element.Handle] = st;
                            applyNow = g_hasActiveConfig && (g_currentConfig.enabled != 0);
                        }
                        LogMsg(
                            "Tracked taskbar frame handle=%llu type=%ls",
                            static_cast<unsigned long long>(element.Handle),
                            element.Type ? element.Type : L"(null)"
                        );
                        if (applyNow) {
                            ScheduleFrameUpdate(st);
                        }
                    }
                }
            } else if (IsRelevantTaskbarElement(element)) {
                bool applyNow = false;
                {
                    std::lock_guard<std::mutex> lock(g_stateMutex);
                    applyNow = g_hasActiveConfig && (g_currentConfig.enabled != 0) && !g_frames.empty();
                }
                if (applyNow) {
                    ApplyToAllTrackedFrames();
                }
            }
        } catch (...) {
            LogMsg("Exception inside OnVisualTreeChange");
        }
        return S_OK;
    }

    HRESULT STDMETHODCALLTYPE OnElementStateChanged(
        InstanceHandle element,
        VisualElementState elementState,
        LPCWSTR context
    ) override {
        (void)element;
        (void)elementState;
        (void)context;
        return S_OK;
    }

private:
    void UnhookSite() {
        try {
            if (m_treeService) {
                m_treeService->UnadviseVisualTreeChange(this);
            }
        } catch (...) {}
        m_treeService = nullptr;
        m_diag = nullptr;
        m_site = nullptr;
    }

    std::atomic<LONG> m_ref{ 1 };
    winrt::com_ptr<IUnknown> m_site;
    winrt::com_ptr<IVisualTreeService> m_treeService;
    winrt::com_ptr<IXamlDiagnostics> m_diag;
};

class TapClassFactory final : public IClassFactory {
public:
    TapClassFactory() { g_objectCount.fetch_add(1); }
    ~TapClassFactory() { g_objectCount.fetch_sub(1); }

    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID riid, void** ppv) override {
        if (!ppv) return E_POINTER;
        *ppv = nullptr;
        if (IsEqualIID(riid, __uuidof(IUnknown)) || IsEqualIID(riid, __uuidof(IClassFactory))) {
            *ppv = static_cast<IClassFactory*>(this);
            AddRef();
            return S_OK;
        }
        return E_NOINTERFACE;
    }

    ULONG STDMETHODCALLTYPE AddRef() override {
        return static_cast<ULONG>(m_ref.fetch_add(1) + 1);
    }

    ULONG STDMETHODCALLTYPE Release() override {
        ULONG r = static_cast<ULONG>(m_ref.fetch_sub(1) - 1);
        if (r == 0) delete this;
        return r;
    }

    HRESULT STDMETHODCALLTYPE CreateInstance(
        IUnknown* pUnkOuter,
        REFIID riid,
        void** ppvObject
    ) override {
        if (!ppvObject) return E_POINTER;
        *ppvObject = nullptr;
        if (pUnkOuter != nullptr) return CLASS_E_NOAGGREGATION;
        auto* tap = new (std::nothrow) PapyrusTap();
        if (!tap) return E_OUTOFMEMORY;
        HRESULT hr = tap->QueryInterface(riid, ppvObject);
        tap->Release();
        return hr;
    }

    HRESULT STDMETHODCALLTYPE LockServer(BOOL fLock) override {
        if (fLock) g_objectCount.fetch_add(1);
        else g_objectCount.fetch_sub(1);
        return S_OK;
    }

private:
    std::atomic<LONG> m_ref{ 1 };
};

} // namespace

BOOL APIENTRY DllMain(HMODULE hModule, DWORD ulReason, LPVOID) {
    if (ulReason == DLL_PROCESS_ATTACH) {
        g_hModule = hModule;
        DisableThreadLibraryCalls(hModule);
    } else if (ulReason == DLL_PROCESS_DETACH) {
        g_shuttingDown.store(true);
        if (g_watchdogWakeEvent) {
            SetEvent(g_watchdogWakeEvent);
        }
    }
    return TRUE;
}

STDAPI DllGetClassObject(REFCLSID rclsid, REFIID riid, LPVOID* ppv) {
    if (!ppv) return E_POINTER;
    *ppv = nullptr;
    if (!IsEqualCLSID(rclsid, CLSID_PAPYRUS_TASKBAR_TAP)) {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    auto* factory = new (std::nothrow) TapClassFactory();
    if (!factory) return E_OUTOFMEMORY;
    HRESULT hr = factory->QueryInterface(riid, ppv);
    factory->Release();
    return hr;
}

STDAPI DllCanUnloadNow(void) {
    return (g_objectCount.load() <= 0 && !g_serverStarted.load()) ? S_OK : S_FALSE;
}
