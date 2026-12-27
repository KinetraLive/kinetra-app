/*
 * Kinetra's DeckLink shim (see kdl.h). Copyright Rørvik Medieteknikk, AGPL-3.0-only (see LICENSE
 * and LICENSE-EXCEPTION.md "Blackmagic Design DeckLink").
 *
 * Built by build.rs with the Blackmagic Desktop Video SDK Include files in ../sdk (Windows: the
 * MIDL output in sdk/win/generated; macOS / Linux: the headers and DeckLinkAPIDispatch.cpp).
 */
#include "kdl.h"

#include <atomic>
#include <cstdio>
#include <cstring>
#include <mutex>
#include <vector>

#ifdef _WIN32
#include <windows.h>
#include <objbase.h>
#include "DeckLinkAPI_h.h"
typedef BOOL dl_bool;
typedef LONGLONG dl_int;
typedef BSTR dl_string;
#define KDL_CALL STDMETHODCALLTYPE
#else
#include "DeckLinkAPI.h"
typedef bool dl_bool;
typedef int64_t dl_int;
#ifdef __APPLE__
typedef CFStringRef dl_string;
#else
typedef const char *dl_string;
#include <cstdlib>
#endif
#define KDL_CALL
#endif

namespace {

/* ---- Platform helpers ------------------------------------------------------------------- */

#ifdef _WIN32
/* COM on the calling thread (multithreaded apartment) for one call; the MTA itself is kept
 * alive once anything was used, so objects outlive the thread that made them. */
struct ComScope {
    HRESULT hr;
    ComScope() {
        hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
        static std::once_flag mta;
        std::call_once(mta, [] {
            CO_MTA_USAGE_COOKIE cookie;
            (void)CoIncrementMTAUsage(&cookie);
        });
    }
    ~ComScope() {
        if (SUCCEEDED(hr)) CoUninitialize();
    }
};
#else
/* Nothing to do without COM. The destructor keeps clang from calling each scope unused. */
struct ComScope {
    ComScope() {}
    ~ComScope() {}
};
#endif

/* Copies a DeckLink string into `out` (UTF-8, NUL-terminated) and frees it. */
void take_string(dl_string s, char *out, size_t cap) {
    if (cap == 0) return;
    out[0] = 0;
    if (!s) return;
#ifdef _WIN32
    int n = WideCharToMultiByte(CP_UTF8, 0, s, -1, out, (int)cap, nullptr, nullptr);
    if (n <= 0) out[0] = 0;
    out[cap - 1] = 0;
    SysFreeString(s);
#elif defined(__APPLE__)
    if (!CFStringGetCString(s, out, (CFIndex)cap, kCFStringEncodingUTF8)) out[0] = 0;
    CFRelease(s);
#else
    snprintf(out, cap, "%s", s);
    free((void *)s);
#endif
}

IDeckLinkIterator *make_iterator() {
#ifdef _WIN32
    IDeckLinkIterator *it = nullptr;
    if (FAILED(CoCreateInstance(CLSID_CDeckLinkIterator, nullptr, CLSCTX_ALL, IID_IDeckLinkIterator,
                                (void **)&it)))
        return nullptr;
    return it;
#else
    return CreateDeckLinkIteratorInstance();
#endif
}

IDeckLinkDiscovery *make_discovery() {
#ifdef _WIN32
    IDeckLinkDiscovery *d = nullptr;
    if (FAILED(CoCreateInstance(CLSID_CDeckLinkDiscovery, nullptr, CLSCTX_ALL,
                                IID_IDeckLinkDiscovery, (void **)&d)))
        return nullptr;
    return d;
#else
    return CreateDeckLinkDiscoveryInstance();
#endif
}

IDeckLinkAPIInformation *make_info() {
#ifdef _WIN32
    IDeckLinkAPIInformation *i = nullptr;
    if (FAILED(CoCreateInstance(CLSID_CDeckLinkAPIInformation, nullptr, CLSCTX_ALL,
                                IID_IDeckLinkAPIInformation, (void **)&i)))
        return nullptr;
    return i;
#else
    return CreateDeckLinkAPIInformationInstance();
#endif
}

template <class T> void release(T *&p) {
    if (p) {
        p->Release();
        p = nullptr;
    }
}

void set_err(char *err, int32_t cap, const char *msg, long hr) {
    if (err && cap > 0) snprintf(err, (size_t)cap, "%s (0x%08lX)", msg, (unsigned long)hr);
}

/* ---- Devices ------------------------------------------------------------------------------ */

/* An output-capable device: its attributes and output interface (both released by the caller),
 * or false. */
bool output_of(IDeckLink *d, IDeckLinkProfileAttributes **attrs, IDeckLinkOutput **out) {
    *attrs = nullptr;
    *out = nullptr;
    if (FAILED(d->QueryInterface(IID_IDeckLinkProfileAttributes, (void **)attrs))) return false;
    dl_int io = 0;
    if (FAILED((*attrs)->GetInt(BMDDeckLinkVideoIOSupport, &io)) ||
        !(io & bmdDeviceSupportsPlayback)) {
        release(*attrs);
        return false;
    }
    dl_int duplex = 0;
    if (SUCCEEDED((*attrs)->GetInt(BMDDeckLinkDuplex, &duplex)) && duplex == bmdDuplexInactive) {
        release(*attrs);
        return false;
    }
    if (FAILED(d->QueryInterface(IID_IDeckLinkOutput, (void **)out))) {
        release(*attrs);
        return false;
    }
    return true;
}

void device_id(IDeckLinkProfileAttributes *a, int32_t index, char *out) {
    dl_int v = 0, sub = 0;
    bool has_sub = SUCCEEDED(a->GetInt(BMDDeckLinkSubDeviceIndex, &sub));
    if (SUCCEEDED(a->GetInt(BMDDeckLinkPersistentID, &v))) {
        if (has_sub)
            snprintf(out, KDL_ID_MAX, "p%llx-%lld", (unsigned long long)v, (long long)sub);
        else
            snprintf(out, KDL_ID_MAX, "p%llx", (unsigned long long)v);
    } else if (SUCCEEDED(a->GetInt(BMDDeckLinkTopologicalID, &v))) {
        snprintf(out, KDL_ID_MAX, "t%llx", (unsigned long long)v);
    } else {
        snprintf(out, KDL_ID_MAX, "i%d", (int)index);
    }
}

bool supports(IDeckLinkOutput *o, uint32_t mode, bool keying) {
    BMDDisplayMode actual = bmdModeUnknown;
    dl_bool ok = false;
    HRESULT hr = o->DoesSupportVideoMode(
        bmdVideoConnectionUnspecified, (BMDDisplayMode)mode, bmdFormat8BitBGRA,
        bmdNoVideoOutputConversion,
        keying ? bmdSupportedVideoModeKeying : bmdSupportedVideoModeDefault, &actual, &ok);
    return SUCCEEDED(hr) && ok;
}

/* The device with this id and its output interface (attributes released), or false. */
bool find_device(const char *id, IDeckLink **dev, IDeckLinkOutput **out,
                 IDeckLinkProfileAttributes **attrs) {
    *dev = nullptr;
    IDeckLinkIterator *it = make_iterator();
    if (!it) return false;
    IDeckLink *d = nullptr;
    int32_t index = 0;
    bool found = false;
    while (!found && it->Next(&d) == S_OK) {
        IDeckLinkProfileAttributes *a = nullptr;
        IDeckLinkOutput *o = nullptr;
        if (output_of(d, &a, &o)) {
            char did[KDL_ID_MAX];
            device_id(a, index, did);
            index++;
            if (strcmp(did, id) == 0) {
                *dev = d;
                *out = o;
                *attrs = a;
                found = true;
                continue;
            }
            release(o);
            release(a);
        }
        release(d);
    }
    release(it);
    return found;
}

/* ---- Callbacks ---------------------------------------------------------------------------- */

class OutputCallback : public IDeckLinkVideoOutputCallback {
  public:
    explicit OutputCallback(kdl_port *port) : port_(port) {}
    HRESULT KDL_CALL QueryInterface(REFIID, void **ppv) override {
        if (ppv) *ppv = nullptr;
        return E_NOINTERFACE;
    }
    ULONG KDL_CALL AddRef() override { return ++refs_; }
    ULONG KDL_CALL Release() override {
        ULONG n = --refs_;
        if (n == 0) delete this;
        return n;
    }
    HRESULT KDL_CALL ScheduledFrameCompleted(IDeckLinkVideoFrame *frame,
                                             BMDOutputFrameCompletionResult result) override;
    HRESULT KDL_CALL ScheduledPlaybackHasStopped() override { return S_OK; }

  private:
    std::atomic<ULONG> refs_{1};
    kdl_port *port_;
};

class NotifyCallback : public IDeckLinkDeviceNotificationCallback {
  public:
    NotifyCallback(kdl_changed_fn f, void *ctx) : f_(f), ctx_(ctx) {}
    HRESULT KDL_CALL QueryInterface(REFIID, void **ppv) override {
        if (ppv) *ppv = nullptr;
        return E_NOINTERFACE;
    }
    ULONG KDL_CALL AddRef() override { return ++refs_; }
    ULONG KDL_CALL Release() override {
        ULONG n = --refs_;
        if (n == 0) delete this;
        return n;
    }
    HRESULT KDL_CALL DeckLinkDeviceArrived(IDeckLink *) override {
        fire();
        return S_OK;
    }
    HRESULT KDL_CALL DeckLinkDeviceRemoved(IDeckLink *) override {
        fire();
        return S_OK;
    }
    void close() {
        std::lock_guard<std::mutex> g(m_);
        closed_ = true;
    }

  private:
    void fire() {
        std::lock_guard<std::mutex> g(m_);
        if (!closed_ && f_) f_(ctx_);
    }
    std::atomic<ULONG> refs_{1};
    std::mutex m_;
    bool closed_ = false;
    kdl_changed_fn f_;
    void *ctx_;
};

} // namespace

/* ---- Ports -------------------------------------------------------------------------------- */

struct kdl_port {
    IDeckLink *dev = nullptr;
    IDeckLinkOutput *out = nullptr;
    IDeckLinkKeyer *keyer = nullptr;
    OutputCallback *cb = nullptr;
    int32_t width = 0, height = 0, row_bytes = 0;
    BMDTimeValue duration = 0;
    BMDTimeScale scale = 0;
    int64_t next = 0;
    int32_t frames_max = 0;
    /* Every frame made: held by the caller, and how many schedulings of it are queued. Free when
     * neither. Guarded by pool_m (the completion callback runs on the driver's thread). */
    struct Slot {
        IDeckLinkMutableVideoFrame *frame;
        bool held;
        int32_t queued;
    };
    std::mutex pool_m;
    std::vector<Slot> all;
    Slot *slot_of(const void *frame) {
        for (Slot &s : all)
            if (static_cast<const void *>(s.frame) == frame) return &s;
        return nullptr;
    }
    std::mutex cb_m;
    bool closing = false;
    kdl_completed_fn completed = nullptr;
    void *ctx = nullptr;
};

HRESULT KDL_CALL OutputCallback::ScheduledFrameCompleted(IDeckLinkVideoFrame *frame,
                                                         BMDOutputFrameCompletionResult result) {
    kdl_port *p = port_;
    {
        std::lock_guard<std::mutex> g(p->pool_m);
        for (kdl_port::Slot &s : p->all) {
            if (static_cast<IDeckLinkVideoFrame *>(s.frame) == frame) {
                if (s.queued > 0) s.queued--;
                break;
            }
        }
    }
    int32_t r = KDL_COMPLETED;
    switch (result) {
    case bmdOutputFrameDisplayedLate: r = KDL_LATE; break;
    case bmdOutputFrameDropped: r = KDL_DROPPED; break;
    case bmdOutputFrameFlushed: r = KDL_FLUSHED; break;
    default: break;
    }
    std::lock_guard<std::mutex> g(p->cb_m);
    if (!p->closing && p->completed) p->completed(p->ctx, r);
    return S_OK;
}

extern "C" {

int32_t kdl_api_version(char *out, int32_t cap) {
    ComScope com;
    if (cap > 0) out[0] = 0;
    IDeckLinkAPIInformation *info = make_info();
    if (!info) return KDL_E_MISSING;
    dl_int v = 0;
    HRESULT hr = info->GetInt(BMDDeckLinkAPIVersion, &v);
    release(info);
    if (FAILED(hr)) return KDL_E_FAILED;
    if (cap > 0)
        snprintf(out, (size_t)cap, "%d.%d.%d", (int)((v >> 24) & 0xFF), (int)((v >> 16) & 0xFF),
                 (int)((v >> 8) & 0xFF));
    return KDL_OK;
}

int32_t kdl_list(kdl_device *out, int32_t cap, const uint32_t *codes, int32_t n_codes,
                 uint8_t *fill_ok, uint8_t *key_ok) {
    ComScope com;
    IDeckLinkIterator *it = make_iterator();
    if (!it) return KDL_E_MISSING;
    int32_t count = 0, index = 0;
    IDeckLink *d = nullptr;
    while (count < cap && it->Next(&d) == S_OK) {
        IDeckLinkProfileAttributes *a = nullptr;
        IDeckLinkOutput *o = nullptr;
        if (output_of(d, &a, &o)) {
            kdl_device *dev = &out[count];
            memset(dev, 0, sizeof(*dev));
            device_id(a, index, dev->id);
            index++;
            dl_string s = nullptr;
            if (SUCCEEDED(d->GetDisplayName(&s))) take_string(s, dev->name, KDL_NAME_MAX);
            s = nullptr;
            if (SUCCEEDED(d->GetModelName(&s))) take_string(s, dev->model, KDL_NAME_MAX);
            dl_bool flag = false;
            dev->internal_keying =
                SUCCEEDED(a->GetFlag(BMDDeckLinkSupportsInternalKeying, &flag)) && flag ? 1 : 0;
            flag = false;
            dev->external_keying =
                SUCCEEDED(a->GetFlag(BMDDeckLinkSupportsExternalKeying, &flag)) && flag ? 1 : 0;
            bool keys = dev->internal_keying || dev->external_keying;
            for (int32_t i = 0; i < n_codes; i++) {
                fill_ok[count * n_codes + i] = supports(o, codes[i], false) ? 1 : 0;
                key_ok[count * n_codes + i] = keys && supports(o, codes[i], true) ? 1 : 0;
            }
            count++;
            release(o);
            release(a);
        }
        release(d);
    }
    release(it);
    return count;
}

int32_t kdl_open(const char *id, uint32_t mode, int32_t keying, uint8_t level, int32_t frames_max,
                 kdl_completed_fn completed, void *ctx, kdl_port **out_port, int32_t *width,
                 int32_t *height, int32_t *upper_first, char *err, int32_t err_cap) {
    ComScope com;
    *out_port = nullptr;
    IDeckLinkIterator *probe = make_iterator();
    if (!probe) return KDL_E_MISSING;
    release(probe);
    IDeckLink *dev = nullptr;
    IDeckLinkOutput *o = nullptr;
    IDeckLinkProfileAttributes *a = nullptr;
    if (!find_device(id, &dev, &o, &a)) {
        set_err(err, err_cap, "The DeckLink device isn't connected", 0);
        return KDL_E_NOT_FOUND;
    }
    release(a);
    bool keys = keying != KDL_KEY_NONE;
    if (!supports(o, mode, keys)) {
        set_err(err, err_cap,
                keys ? "The device can't key in this video mode"
                     : "The device can't play this video mode",
                0);
        release(o);
        release(dev);
        return KDL_E_UNSUPPORTED;
    }
    IDeckLinkDisplayMode *dm = nullptr;
    HRESULT hr = o->GetDisplayMode((BMDDisplayMode)mode, &dm);
    if (FAILED(hr) || !dm) {
        set_err(err, err_cap, "GetDisplayMode failed", hr);
        release(o);
        release(dev);
        return KDL_E_UNSUPPORTED;
    }
    kdl_port *p = new kdl_port();
    p->dev = dev;
    p->out = o;
    p->width = (int32_t)dm->GetWidth();
    p->height = (int32_t)dm->GetHeight();
    p->row_bytes = p->width * 4;
    dm->GetFrameRate(&p->duration, &p->scale);
    *upper_first = dm->GetFieldDominance() == bmdUpperFieldFirst ? 1 : 0;
    release(dm);
    p->frames_max = frames_max > 0 ? frames_max : 8;
    p->completed = completed;
    p->ctx = ctx;
    *width = p->width;
    *height = p->height;

    hr = o->EnableVideoOutput((BMDDisplayMode)mode, bmdVideoOutputFlagDefault);
    if (FAILED(hr)) {
        set_err(err, err_cap,
                hr == E_ACCESSDENIED ? "The DeckLink device is in use by another program"
                                     : "Couldn't turn the DeckLink output on",
                hr);
        kdl_close(p);
        return KDL_E_FAILED;
    }
    if (keys) {
        hr = dev->QueryInterface(IID_IDeckLinkKeyer, (void **)&p->keyer);
        if (SUCCEEDED(hr)) hr = p->keyer->Enable(keying == KDL_KEY_EXTERNAL);
        if (SUCCEEDED(hr) && keying == KDL_KEY_INTERNAL) hr = p->keyer->SetLevel(level);
        if (FAILED(hr)) {
            set_err(err, err_cap, "Couldn't turn the DeckLink keyer on", hr);
            kdl_close(p);
            return KDL_E_UNSUPPORTED;
        }
    }
    p->cb = new OutputCallback(p);
    hr = o->SetScheduledFrameCompletionCallback(p->cb);
    if (FAILED(hr)) {
        set_err(err, err_cap, "SetScheduledFrameCompletionCallback failed", hr);
        kdl_close(p);
        return KDL_E_FAILED;
    }
    *out_port = p;
    return KDL_OK;
}

int32_t kdl_acquire(kdl_port *p, void **frame, uint8_t **data, int32_t *row_bytes) {
    IDeckLinkMutableVideoFrame *f = nullptr;
    {
        std::lock_guard<std::mutex> g(p->pool_m);
        for (kdl_port::Slot &s : p->all) {
            if (!s.held && s.queued == 0) {
                s.held = true;
                f = s.frame;
                break;
            }
        }
        if (!f && (int32_t)p->all.size() >= p->frames_max) return KDL_E_BUSY;
    }
    if (!f) {
        ComScope com;
        HRESULT hr = p->out->CreateVideoFrame(p->width, p->height, p->row_bytes,
                                              bmdFormat8BitBGRA, bmdFrameFlagDefault, &f);
        if (FAILED(hr) || !f) return KDL_E_FAILED;
        std::lock_guard<std::mutex> g(p->pool_m);
        p->all.push_back(kdl_port::Slot{f, true, 0});
    }
    void *bytes = nullptr;
    if (FAILED(f->GetBytes(&bytes)) || !bytes) {
        kdl_release(p, f);
        return KDL_E_FAILED;
    }
    *frame = f;
    *data = (uint8_t *)bytes;
    *row_bytes = p->row_bytes;
    return KDL_OK;
}

int32_t kdl_schedule(kdl_port *p, void *frame) {
    IDeckLinkMutableVideoFrame *f = (IDeckLinkMutableVideoFrame *)frame;
    {
        /* Counted first: the completion may come before ScheduleVideoFrame returns. */
        std::lock_guard<std::mutex> g(p->pool_m);
        kdl_port::Slot *s = p->slot_of(frame);
        if (!s) return KDL_E_FAILED;
        s->queued++;
    }
    HRESULT hr = p->out->ScheduleVideoFrame(f, p->next * p->duration, p->duration, p->scale);
    if (FAILED(hr)) {
        std::lock_guard<std::mutex> g(p->pool_m);
        kdl_port::Slot *s = p->slot_of(frame);
        if (s && s->queued > 0) s->queued--;
        return KDL_E_FAILED;
    }
    p->next++;
    return KDL_OK;
}

void kdl_release(kdl_port *p, void *frame) {
    std::lock_guard<std::mutex> g(p->pool_m);
    kdl_port::Slot *s = p->slot_of(frame);
    if (s) s->held = false;
}

int32_t kdl_resync(kdl_port *p, int32_t ahead) {
    BMDTimeValue t = 0;
    double speed = 0;
    if (FAILED(p->out->GetScheduledStreamTime(p->scale, &t, &speed))) return KDL_E_FAILED;
    int64_t now = p->duration > 0 ? (int64_t)(t / p->duration) : 0;
    if (p->next < now + ahead) p->next = now + ahead;
    return KDL_OK;
}

int32_t kdl_start(kdl_port *p) {
    HRESULT hr = p->out->StartScheduledPlayback(0, p->scale, 1.0);
    return FAILED(hr) ? KDL_E_FAILED : KDL_OK;
}

int32_t kdl_buffered(kdl_port *p, uint32_t *n) {
    *n = 0;
    return FAILED(p->out->GetBufferedVideoFrameCount(n)) ? KDL_E_FAILED : KDL_OK;
}

int32_t kdl_reference(kdl_port *p) {
    BMDReferenceStatus s = (BMDReferenceStatus)0;
    if (FAILED(p->out->GetReferenceStatus(&s))) return KDL_REF_NONE;
    if (s & bmdReferenceNotSupportedByHardware) return KDL_REF_NONE;
    return (s & bmdReferenceLocked) ? KDL_REF_LOCKED : KDL_REF_NOT_LOCKED;
}

void kdl_close(kdl_port *p) {
    if (!p) return;
    ComScope com;
    {
        std::lock_guard<std::mutex> g(p->cb_m);
        p->closing = true;
    }
    if (p->out) {
        BMDTimeValue stopped = 0;
        p->out->StopScheduledPlayback(0, &stopped, 0);
        p->out->SetScheduledFrameCompletionCallback(nullptr);
    }
    if (p->keyer) {
        p->keyer->Disable();
        release(p->keyer);
    }
    if (p->out) p->out->DisableVideoOutput();
    {
        std::lock_guard<std::mutex> g(p->pool_m);
        for (kdl_port::Slot &s : p->all) s.frame->Release();
        p->all.clear();
    }
    release(p->out);
    release(p->dev);
    if (p->cb) {
        p->cb->Release();
        p->cb = nullptr;
    }
    delete p;
}

} // extern "C"

/* ---- Device notifications ---------------------------------------------------------------- */

struct kdl_watch {
    IDeckLinkDiscovery *discovery = nullptr;
    NotifyCallback *cb = nullptr;
};

extern "C" {

int32_t kdl_watch_start(kdl_changed_fn changed, void *ctx, kdl_watch **out) {
    ComScope com;
    *out = nullptr;
    IDeckLinkDiscovery *d = make_discovery();
    if (!d) return KDL_E_MISSING;
    kdl_watch *w = new kdl_watch();
    w->discovery = d;
    w->cb = new NotifyCallback(changed, ctx);
    if (FAILED(d->InstallDeviceNotifications(w->cb))) {
        w->cb->close();
        w->cb->Release();
        release(w->discovery);
        delete w;
        return KDL_E_FAILED;
    }
    *out = w;
    return KDL_OK;
}

void kdl_watch_stop(kdl_watch *w) {
    if (!w) return;
    ComScope com;
    w->cb->close();
    w->discovery->UninstallDeviceNotifications();
    w->cb->Release();
    release(w->discovery);
    delete w;
}

} // extern "C"
