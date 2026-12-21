// Objective-C exceptions on top of libc++abi: what libobjc does on macOS.
#include <cxxabi.h>
#include <cstdint>
#include <cstring>
#include <exception>
#include <typeinfo>
#include <unwind.h>

extern "C" {
typedef void *id;
typedef void *Class;
id objc_retain(id);
void objc_release(id);
Class objc_getClass(const char *);
Class object_getClass(id);
Class class_getSuperclass(Class);
const char *class_getName(Class);





_Unwind_Reason_Code __gxx_personality_v0(int, _Unwind_Action, uint64_t, _Unwind_Exception *, _Unwind_Context *);

struct TypeInfo { const void *const *vtable; const char *name; Class cls; };
struct Thrown { id obj; TypeInfo type; };

static void nothing(void *) {}
static bool can_catch(const TypeInfo *want, const TypeInfo *thrown, void *&ptr);
// Same slots as libc++abi's __shim_type_info: two destructors, two no-ops, can_catch.
__attribute__((visibility("default"))) const void *objc_ehtype_vtable[7] = {
    nullptr, nullptr, (void *)nothing, (void *)nothing, (void *)nothing, (void *)nothing, (void *)can_catch};
__attribute__((visibility("default"))) TypeInfo OBJC_EHTYPE_id = {objc_ehtype_vtable + 2, "id", nullptr};
__attribute__((visibility("default"))) TypeInfo ehtype_NSException __asm__("_OBJC_EHTYPE_$_NSException") = {objc_ehtype_vtable + 2, "NSException", nullptr};

static bool can_catch(const TypeInfo *want, const TypeInfo *thrown, void *&ptr) {
    if (thrown->vtable != objc_ehtype_vtable + 2) return false;
    id obj = *(id *)ptr;
    if (want != &OBJC_EHTYPE_id) {
        Class c = object_getClass(obj);
        while (c && strcmp(class_getName(c), want->name) != 0) c = class_getSuperclass(c);
        if (!c) return false;
    }
    ptr = obj;
    return true;
}
static void drop(void *p) { objc_release(((Thrown *)p)->obj); }

[[noreturn]] __attribute__((visibility("default"))) void objc_exception_throw(id obj) {
    Thrown *t = (Thrown *)abi::__cxa_allocate_exception(sizeof(Thrown));
    t->obj = objc_retain(obj);
    t->type = {objc_ehtype_vtable + 2, class_getName(object_getClass(obj)), object_getClass(obj)};
    abi::__cxa_throw(t, (std::type_info *)&t->type, drop);
    __builtin_trap();
}
[[noreturn]] __attribute__((visibility("default"))) void objc_exception_rethrow() { abi::__cxa_rethrow(); }
__attribute__((visibility("default"))) id objc_begin_catch(void *e) { return abi::__cxa_begin_catch(e); }
__attribute__((visibility("default"))) void objc_end_catch() { abi::__cxa_end_catch(); }
[[noreturn]] __attribute__((visibility("default"))) void objc_terminate() { std::terminate(); }
__attribute__((visibility("default"))) _Unwind_Reason_Code __objc_personality_v0(int v, _Unwind_Action a, uint64_t c, _Unwind_Exception *e, _Unwind_Context *x) {
    return __gxx_personality_v0(v, a, c, e, x);
}
// Uncaught exceptions: Machdock shows the message.
[[noreturn]] void _machdock_uncaught(id, const char *, const char *);
[[noreturn]] static void on_terminate() {
    std::type_info *t = abi::__cxa_current_exception_type();
    if (!t) _machdock_uncaught(nullptr, "std::terminate", nullptr);
    if (((TypeInfo *)t)->vtable == objc_ehtype_vtable + 2) {
        Thrown *x = (Thrown *)((char *)t - offsetof(Thrown, type));
        _machdock_uncaught(x->obj, nullptr, nullptr);
    }
    const char *what = nullptr;
    try { throw; } catch (std::exception &e) { what = e.what(); } catch (...) {}
    _machdock_uncaught(nullptr, t->name(), what);
}
__attribute__((constructor)) static void setup() { std::set_terminate(on_terminate); }
}
