// The layouts behind the locks of newer Swift; the code for them is compiled into the apps.
public struct _Cell<Value> { var raw: Value }
public struct _MutexHandle { let value: _Cell<UInt32> }
@frozen public struct Mutex<Value> { let handle: _MutexHandle; let value: _Cell<Value> }
