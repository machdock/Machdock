#pragma once
#include <objc/objc.h>
#include <CoreGraphics/CoreGraphics.h>
typedef double NSTimeInterval;
typedef enum __attribute__((enum_extensibility(open), swift_name("ComparisonResult"))) NSComparisonResult : NSInteger { NSOrderedAscending = -1, NSOrderedSame, NSOrderedDescending } NSComparisonResult;
@class NSData;
@interface NSString : NSObject
@property (readonly) NSUInteger length;
- (unsigned short)characterAtIndex:(NSUInteger)index;
- (nullable NSData *)dataUsingEncoding:(NSUInteger)encoding allowLossyConversion:(BOOL)lossy __attribute__((swift_name("wmData(_:lossy:)")));
- (NSComparisonResult)localizedStandardCompare:(nonnull NSString *)string;
- (NSComparisonResult)localizedCaseInsensitiveCompare:(nonnull NSString *)string;
@end
@interface NSArray : NSObject
@property (readonly) NSUInteger count;
- (nonnull id)objectAtIndex:(NSUInteger)index __attribute__((swift_name("object(at:)")));
@end
@interface NSMutableArray : NSArray
- (nonnull instancetype)init;
- (void)addObject:(nonnull id)object __attribute__((swift_name("add(_:)")));
@end
@interface NSDictionary : NSObject
@property (readonly) NSUInteger count;
@end
@class NSURL, NSString;
@interface NSData : NSObject
@property (readonly) NSUInteger length;
- (void)getBytes:(void *_Nonnull)buffer length:(NSUInteger)length __attribute__((swift_name("wmCopy(_:length:)")));
+ (nonnull NSData *)dataWithBytes:(const void *_Nonnull)bytes length:(NSUInteger)length __attribute__((swift_name("wmMake(_:length:)")));
+ (nullable NSData *)dataWithContentsOfURL:(NSURL *_Nonnull)url __attribute__((swift_name("wmRead(_:)")));
- (BOOL)writeToURL:(NSURL *_Nonnull)url atomically:(BOOL)atomically __attribute__((swift_name("write(to:atomically:)")));
@end
@interface NSDate : NSObject
@end
@interface NSURL : NSObject
+ (nonnull NSURL *)fileURLWithPath:(NSString *_Nonnull)path __attribute__((swift_name("wmFile(_:)")));
- (nonnull NSURL *)URLByAppendingPathComponent:(NSString *_Nonnull)name __attribute__((swift_name("wmAdding(_:)")));
@end
@interface NSURLRequest : NSObject
@end
typedef enum __attribute__((enum_extensibility(open), swift_name("NSURLRequest.CachePolicy"))) NSURLRequestCachePolicy : NSUInteger { NSURLRequestUseProtocolCachePolicy = 0, NSURLRequestReloadIgnoringLocalCacheData = 1 } NSURLRequestCachePolicy;
__attribute__((swift_name("URLResponse")))
@interface NSURLResponse : NSObject
@end
@interface NSError : NSObject
@end
@interface NSCoder : NSObject
- (nullable id)decodeObjectForKey:(nonnull NSString *)key __attribute__((swift_name("wmDecode(_:)")));
@end
@interface NSLocale : NSObject
@end
typedef enum __attribute__((enum_extensibility(open), swift_name("NSLocale.LanguageDirection"))) NSLocaleLanguageDirection : NSUInteger {
    NSLocaleLanguageDirectionUnknown, NSLocaleLanguageDirectionLeftToRight, NSLocaleLanguageDirectionRightToLeft,
    NSLocaleLanguageDirectionTopToBottom, NSLocaleLanguageDirectionBottomToTop } NSLocaleLanguageDirection;
@interface NSTimeZone : NSObject
@end
__attribute__((swift_name("Bundle")))
@interface NSBundle : NSObject
@property (class, readonly, strong, nonnull) NSBundle *mainBundle __attribute__((swift_name("main")));
+ (nonnull NSBundle *)bundleForClass:(nonnull Class)cls __attribute__((swift_name("init(for:)")));
- (nullable instancetype)initWithPath:(nonnull NSString *)path;
- (nullable id)objectForInfoDictionaryKey:(nonnull NSString *)key __attribute__((swift_name("wmInfo(_:)")));
- (nonnull NSString *)localizedStringForKey:(nonnull NSString *)key value:(nullable NSString *)value table:(nullable NSString *)table;
@end
typedef NSString *NSNotificationName __attribute__((swift_wrapper(struct))) __attribute__((swift_name("NSNotification.Name")));
@interface NSNotification : NSObject
@property (nullable, readonly, strong) id object;
@end
__attribute__((swift_name("NotificationCenter")))
@interface NSNotificationCenter : NSObject
@property (class, readonly, strong, nonnull) NSNotificationCenter *defaultCenter __attribute__((swift_name("default")));
- (nonnull id)addObserverForName:(nullable NSNotificationName)name object:(nullable id)obj queue:(nullable id)queue usingBlock:(void (^ _Nonnull)(NSNotification *_Nonnull note))block __attribute__((swift_name("addObserver(forName:object:queue:using:)")));
- (void)removeObserver:(nonnull id)observer;
- (void)postNotification:(nonnull NSNotification *)notification __attribute__((swift_name("wmPost(_:)")));
@end
__attribute__((swift_name("DispatchQueue")))
@interface OS_dispatch_queue : NSObject
@end
@interface NSThread : NSObject
+ (BOOL)isMainThread __attribute__((swift_name("wmIsMain()")));
@end
@protocol NSSecureCoding <NSObject>
@end
@interface NSMetadataQuery : NSObject
@end
typedef struct { int wmBits; unsigned short wmMantissa[8]; } NSDecimal __attribute__((swift_name("Decimal")));
typedef struct { long long value; int timescale; unsigned int flags; long long epoch; } CMTime;
typedef enum __attribute__((enum_extensibility(open))) CGImagePropertyOrientation : unsigned int { kCGImagePropertyOrientationUp = 1, kCGImagePropertyOrientationDown = 3 } CGImagePropertyOrientation;
void dispatch_async(OS_dispatch_queue *_Nonnull queue, void (^ _Nonnull block)(void));
__attribute__((swift_name("Formatter")))
@interface NSFormatter : NSObject
@end
__attribute__((swift_name("DateFormatter")))
@interface NSDateFormatter : NSObject
- (nonnull instancetype)init;
@property (copy, nonnull) NSString *dateFormat;
@property (copy, nonnull) NSLocale *locale;
@property (copy, nonnull) NSTimeZone *timeZone;
@property NSUInteger dateStyle;
@property NSUInteger timeStyle;
- (nonnull NSString *)stringFromDate:(nonnull NSDate *)date;
- (nullable NSDate *)dateFromString:(nonnull NSString *)string;
- (void)setLocalizedDateFormatFromTemplate:(nonnull NSString *)template_;
@end
@interface NSNumber : NSObject
- (nonnull instancetype)initWithDouble:(double)v;
@property (readonly) double doubleValue;
@end
__attribute__((swift_name("NumberFormatter")))
@interface NSNumberFormatter : NSFormatter
@property NSUInteger numberStyle;
@property NSUInteger minimumFractionDigits;
@property NSUInteger maximumFractionDigits;
@property NSUInteger minimumIntegerDigits;
@property BOOL usesGroupingSeparator;
@property (copy, nonnull) NSLocale *locale;
- (nullable NSString *)stringFromNumber:(nonnull NSNumber *)number;
- (nullable NSNumber *)numberFromString:(nonnull NSString *)string;
@end
__attribute__((swift_name("ByteCountFormatter")))
@interface NSByteCountFormatter : NSFormatter
+ (nonnull NSString *)stringFromByteCount:(long long)byteCount countStyle:(NSInteger)countStyle;
@end
__attribute__((swift_name("FileHandle")))
@interface NSFileHandle : NSObject
- (nonnull NSData *)readDataOfLength:(NSUInteger)length;
@end
typedef enum __attribute__((enum_extensibility(open), swift_name("FileManager.SearchPathDirectory"))) NSSearchPathDirectory : NSUInteger { NSApplicationDirectory = 1, NSLibraryDirectory = 5,
    NSDocumentDirectory = 9, NSDesktopDirectory = 12, NSCachesDirectory = 13, NSApplicationSupportDirectory = 14, NSDownloadsDirectory = 15 } NSSearchPathDirectory;
typedef enum __attribute__((flag_enum, enum_extensibility(open), swift_name("FileManager.SearchPathDomainMask"))) NSSearchPathDomainMask : NSUInteger { NSUserDomainMask = 1, NSLocalDomainMask = 2 } NSSearchPathDomainMask;
NSString *_Nonnull NSTemporaryDirectory(void);
NSString *_Nonnull NSHomeDirectory(void);
__attribute__((swift_name("FileManager")))
@interface NSFileManager : NSObject
@property (class, readonly, strong, nonnull) NSFileManager *defaultManager __attribute__((swift_name("default")));
- (nullable NSURL *)URLForDirectory:(NSSearchPathDirectory)directory inDomain:(NSSearchPathDomainMask)domain appropriateForURL:(nullable NSURL *)url create:(BOOL)shouldCreate error:(NSError *_Nullable *_Nullable)error __attribute__((swift_name("url(for:in:appropriateFor:create:)")));
- (BOOL)fileExistsAtPath:(nonnull NSString *)path isDirectory:(nullable signed char *)isDirectory;
@end
__attribute__((swift_name("URLSessionTaskDelegate")))
@protocol NSURLSessionTaskDelegate <NSObject>
@end
__attribute__((swift_name("URLSessionTask")))
@interface NSURLSessionTask : NSObject
- (void)resume;
- (void)cancel;
@end
__attribute__((swift_name("URLSessionDataTask")))
@interface NSURLSessionDataTask : NSURLSessionTask
@end
__attribute__((swift_name("URLSession")))
@interface NSURLSession : NSObject
- (nonnull NSURLSessionDataTask *)dataTaskWithRequest:(nonnull NSURLRequest *)request;
- (nonnull NSURLSessionDataTask *)dataTaskWithRequest:(nonnull NSURLRequest *)request completionHandler:(void (^ _Nonnull)(NSData *_Nullable data, NSURLResponse *_Nullable response, NSError *_Nullable error))completionHandler;
@end
@interface NSAttributedString : NSObject
- (nonnull instancetype)initWithString:(nonnull NSString *)str attributes:(nullable NSDictionary *)attrs;
@property (readonly, copy, nonnull) NSString *string;
@end
@interface NSMutableAttributedString : NSAttributedString
- (void)appendAttributedString:(nonnull NSAttributedString *)attrString;
@end
__attribute__((swift_name("UserDefaults")))
@interface NSUserDefaults : NSObject
@property (class, readonly, strong, nonnull) NSUserDefaults *standardUserDefaults __attribute__((swift_name("standard")));
- (nullable id)objectForKey:(nonnull NSString *)defaultName;
- (void)setObject:(nullable id)value forKey:(nonnull NSString *)defaultName;
- (void)removeObjectForKey:(nonnull NSString *)defaultName;
@end
typedef struct _NSRange { NSUInteger location; NSUInteger length; } NSRange;
__attribute__((swift_name("Progress")))
@interface NSProgress : NSObject
@property (readonly) double fractionCompleted;
@end
@interface NSItemProvider : NSObject
@end
__attribute__((swift_name("FileWrapper")))
@interface NSFileWrapper : NSObject
- (nonnull instancetype)initRegularFileWithContents:(nonnull NSData *)contents;
- (nullable instancetype)initWithURL:(nonnull NSURL *)url options:(NSUInteger)options error:(NSError *_Nullable *_Nullable)error __attribute__((swift_name("init(wmURL:options:)")));
- (BOOL)writeToURL:(nonnull NSURL *)url options:(NSUInteger)options originalContentsURL:(nullable NSURL *)original error:(NSError *_Nullable *_Nullable)error __attribute__((swift_name("wmWrite(to:options:original:)")));
@property (nullable, copy, readonly) NSData *regularFileContents;
@property (nullable, copy) NSString *filename;
@end
@interface NSFileWrapper (Machdock)
+ (nonnull instancetype)wmFileWithData:(nonnull NSData *)data __attribute__((swift_name("wmFile(with:)")));
+ (nonnull instancetype)wmFileAtURL:(nonnull NSURL *)url __attribute__((swift_name("wmFile(at:)")));
@end
__attribute__((swift_name("UndoManager")))
@interface NSUndoManager : NSObject
@property (readonly) BOOL canUndo;
@property (readonly) BOOL canRedo;
- (void)undo;
- (void)redo;
@end
@interface NSFormatter (Objects)
- (nullable NSString *)stringForObjectValue:(nullable id)obj __attribute__((swift_name("wmString(_:)")));
- (BOOL)getObjectValue:(out id _Nullable *_Nullable)obj forString:(nonnull NSString *)string errorDescription:(NSString *_Nullable *_Nullable)error __attribute__((swift_name("wmObject(_:_:_:)")));
@end
