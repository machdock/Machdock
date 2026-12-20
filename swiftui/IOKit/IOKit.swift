// Constants Apple's Swift layer over IOKit adds (values from the C macros iokit_common_err).
public var kIOReturnSuccess: Int32 { Int32(bitPattern: 0x0) }
public var kIOReturnError: Int32 { Int32(bitPattern: 0xe00002bc) }
public var kIOReturnNoMemory: Int32 { Int32(bitPattern: 0xe00002bd) }
public var kIOReturnNoResources: Int32 { Int32(bitPattern: 0xe00002be) }
public var kIOReturnNoDevice: Int32 { Int32(bitPattern: 0xe00002c0) }
public var kIOReturnNotPrivileged: Int32 { Int32(bitPattern: 0xe00002c1) }
public var kIOReturnBadArgument: Int32 { Int32(bitPattern: 0xe00002c2) }
public var kIOReturnExclusiveAccess: Int32 { Int32(bitPattern: 0xe00002c5) }
public var kIOReturnUnsupported: Int32 { Int32(bitPattern: 0xe00002c7) }
public var kIOReturnNotOpen: Int32 { Int32(bitPattern: 0xe00002cd) }
public var kIOReturnBusy: Int32 { Int32(bitPattern: 0xe00002d5) }
public var kIOReturnTimeout: Int32 { Int32(bitPattern: 0xe00002d6) }
public var kIOReturnNotReady: Int32 { Int32(bitPattern: 0xe00002d8) }
public var kIOReturnNotPermitted: Int32 { Int32(bitPattern: 0xe00002e2) }
public var kIOReturnAborted: Int32 { Int32(bitPattern: 0xe00002eb) }
public var kIOReturnNotFound: Int32 { Int32(bitPattern: 0xe00002f0) }
