// Test app A: Foundation command-line program (built with ARC and with MRC).
#import <Foundation/Foundation.h>
#include <stdio.h>

#if __has_feature(objc_arc)
#define MODE "ARC"
#define AUTORELEASE(x) (x)
#define RELEASE(x)
#else
#define MODE "MRC"
#define AUTORELEASE(x) [(x) autorelease]
#define RELEASE(x) [(x) release]
#endif

static int deallocs = 0;
static int loads = 0;

@interface Animal : NSObject {
    int _legs;
}
@property (nonatomic, copy) NSString *name;
@property (nonatomic) NSInteger age;
- (instancetype)initWithName:(NSString *)name legs:(int)legs;
- (NSString *)sound;
- (NSString *)describe;
@end

@implementation Animal
+ (void)load { loads++; }
- (instancetype)initWithName:(NSString *)name legs:(int)legs {
    if ((self = [super init])) {
        _name = [name copy];
        _legs = legs;
    }
    return self;
}
- (NSString *)sound { return @"..."; }
- (NSString *)describe {
    return [NSString stringWithFormat:@"%@ (%d Beine, %ld Jahre) macht %@", self.name, _legs, (long)self.age, [self sound]];
}
- (void)dealloc {
    deallocs++;
#if !__has_feature(objc_arc)
    [_name release];
    [super dealloc];
#endif
}
@end

@interface Dog : Animal
@property (nonatomic) BOOL good;
@end
@implementation Dog
- (NSString *)sound { return @"Wuff"; }
- (NSString *)describe {
    return [[super describe] stringByAppendingFormat:@"%@", self.good ? @", braver Hund" : @""];
}
@end

@interface Animal (Extras)
- (NSString *)shout;
@end
@implementation Animal (Extras)
- (NSString *)shout { return [[self sound] uppercaseString]; }
@end

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        printf("Modus: %s\n", MODE);
        NSString *s = @"Hallo";
        NSString *t = [s stringByAppendingString:@" Welt"];
        NSLog(@"%@ – Länge %lu", t, (unsigned long)t.length);
        printf("%s\n", [[NSString stringWithFormat:@"%@ %d %.2f %s", t, 42, 3.14159, "c"] UTF8String]);

        NSMutableArray *arr = [NSMutableArray array];
        for (int i = 0; i < 5; i++) [arr addObject:@(i * i)];
        [arr addObject:@"text"];
        NSArray *lit = @[@1, @"zwei", @3.5];
        int sum = 0;
        for (id o in arr) if ([o isKindOfClass:[NSNumber class]]) sum += [o intValue];
        printf("Summe %d, Anzahl %lu, lit[1]=%s\n", sum, (unsigned long)arr.count, [lit[1] UTF8String]);
        printf("Array: %s\n", [[arr componentsJoinedByString:@","] UTF8String]);

        NSDictionary *d = @{@"eins": @1, @"zwei": @2};
        NSMutableDictionary *md = [d mutableCopy];
        md[@"drei"] = @3;
        printf("dict: %lu Einträge, drei=%d, fehlt=%s\n", (unsigned long)md.count, [md[@"drei"] intValue], md[@"vier"] ? "ja" : "nein");
        RELEASE(md);
        NSLog(@"Zahl %@ und Liste %@", @7, @[@"a", @"b c"]);

        Animal *a = AUTORELEASE([[Animal alloc] initWithName:@"Katze" legs:4]);
        a.age = 3;
        Dog *dog = AUTORELEASE([[Dog alloc] initWithName:@"Rex" legs:4]);
        dog.good = YES;
        dog.age = 5;
        printf("%s\n%s\n", [[a describe] UTF8String], [[dog describe] UTF8String]);
        printf("Kategorie: %s, Klasse: %s, isKind: %d, responds: %d\n", [[dog shout] UTF8String],
               [NSStringFromClass([dog class]) UTF8String], [dog isKindOfClass:[Animal class]],
               [dog respondsToSelector:@selector(shout)]);
        printf("+load: %d\n", loads);
        NSNumber *n = @(2.5);
        printf("Zahl: %s, int %d\n", [[n description] UTF8String], [@"123" intValue]);
    }
    printf("dealloc: %d\n", deallocs);
    return 0;
}
