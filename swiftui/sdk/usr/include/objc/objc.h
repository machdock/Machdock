// Minimal declarations Machdock needs to build its own SwiftUI (no Apple header is used).
#pragma once
typedef struct objc_class *Class;
typedef struct objc_selector *SEL;
#if defined(__arm64__)
typedef _Bool BOOL;
#else
typedef signed char BOOL;
#endif
#define nil ((id)0)
#define YES ((BOOL)1)
#define NO ((BOOL)0)
typedef long NSInteger;
typedef unsigned long NSUInteger;
@protocol NSObject
- (BOOL)isEqual:(id)object;
@property (readonly) NSUInteger hash;
@end
@interface NSObject <NSObject>
+ (instancetype)alloc;
- (instancetype)init;
@end
