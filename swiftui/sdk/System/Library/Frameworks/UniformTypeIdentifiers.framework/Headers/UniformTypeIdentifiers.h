#pragma once
#include <Foundation/Foundation.h>
@interface NSSet : NSObject
@property (readonly, copy, nonnull) NSArray *allObjects;
@end
__attribute__((swift_name("UTTypeReference")))
@interface UTType : NSObject
+ (nullable UTType *)typeWithIdentifier:(nonnull NSString *)identifier __attribute__((swift_name("known(_:)")));
+ (nonnull UTType *)importedTypeWithIdentifier:(nonnull NSString *)identifier __attribute__((swift_name("imported(_:)")));
+ (nullable UTType *)typeWithFilenameExtension:(nonnull NSString *)ext conformingToType:(nullable UTType *)type __attribute__((swift_name("ext(_:_:)")));
+ (nullable UTType *)typeWithMIMEType:(nonnull NSString *)type __attribute__((swift_name("mime(_:)")));
@property (readonly, nonnull) NSString *identifier;
@property (readonly, nullable) NSString *preferredFilenameExtension;
@property (readonly, nullable) NSString *preferredMIMEType;
@property (readonly, nullable) NSString *localizedDescription;
@property (readonly) BOOL isDynamic;
@property (readonly) BOOL isDeclared;
@property (readonly, nonnull) NSDictionary *tags;
@property (readonly, nonnull) NSSet *supertypes;
- (BOOL)conformsToType:(nonnull UTType *)type __attribute__((swift_name("conforms(_:)")));
@end
