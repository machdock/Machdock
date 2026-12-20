#pragma once
#include <objc/objc.h>
typedef unsigned char os_log_type_t __attribute__((swift_wrapper(struct)));
@interface OS_os_log : NSObject
- (nonnull instancetype)init;
@end
