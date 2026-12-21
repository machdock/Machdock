/* Minimal AppKit declarations for Machdock test apps (subset implemented by Machdock). */
#pragma once
#import <Foundation/Foundation.h>

@class NSWindow, NSMenu, NSView, NSEvent, NSFont, NSColor;

typedef NS_ENUM(NSInteger, NSApplicationActivationPolicy) {
    NSApplicationActivationPolicyRegular = 0,
    NSApplicationActivationPolicyAccessory = 1,
    NSApplicationActivationPolicyProhibited = 2,
};
typedef NS_OPTIONS(NSUInteger, NSWindowStyleMask) {
    NSWindowStyleMaskBorderless = 0,
    NSWindowStyleMaskTitled = 1 << 0,
    NSWindowStyleMaskClosable = 1 << 1,
    NSWindowStyleMaskMiniaturizable = 1 << 2,
    NSWindowStyleMaskResizable = 1 << 3,
};
typedef NS_ENUM(NSUInteger, NSBackingStoreType) { NSBackingStoreBuffered = 2 };
typedef NS_OPTIONS(NSUInteger, NSAutoresizingMaskOptions) {
    NSViewNotSizable = 0, NSViewMinXMargin = 1, NSViewWidthSizable = 2, NSViewMaxXMargin = 4,
    NSViewMinYMargin = 8, NSViewHeightSizable = 16, NSViewMaxYMargin = 32,
};
typedef NS_ENUM(NSUInteger, NSBezelStyle) { NSBezelStyleRounded = 1 };
typedef NS_ENUM(NSUInteger, NSButtonType) { NSButtonTypeMomentaryPushIn = 7, NSButtonTypeSwitch = 3, NSButtonTypeRadio = 4 };
typedef NS_ENUM(NSInteger, NSControlStateValue) { NSControlStateValueOff = 0, NSControlStateValueOn = 1 };
typedef NS_ENUM(NSUInteger, NSTextAlignment) { NSTextAlignmentLeft = 0, NSTextAlignmentRight = 1, NSTextAlignmentCenter = 2 };
typedef NS_OPTIONS(NSUInteger, NSEventModifierFlags) {
    NSEventModifierFlagShift = 1 << 17, NSEventModifierFlagOption = 1 << 19, NSEventModifierFlagCommand = 1 << 20,
};
typedef NS_ENUM(NSUInteger, NSAlertStyle) { NSAlertStyleWarning = 0, NSAlertStyleInformational = 1, NSAlertStyleCritical = 2 };
typedef NSInteger NSModalResponse;
#define NSAlertFirstButtonReturn 1000
#define NSAlertSecondButtonReturn 1001
typedef NS_ENUM(NSUInteger, NSApplicationTerminateReply) { NSTerminateCancel = 0, NSTerminateNow = 1 };
typedef double NSFontWeight;
#define NSFontWeightRegular 0.0
#define NSFontWeightBold 0.4

@interface NSResponder : NSObject
- (void)mouseDown:(NSEvent *)e;
- (void)mouseUp:(NSEvent *)e;
- (void)mouseDragged:(NSEvent *)e;
@end

@interface NSFont : NSObject
+ (NSFont *)systemFontOfSize:(CGFloat)s;
+ (NSFont *)boldSystemFontOfSize:(CGFloat)s;
+ (NSFont *)systemFontOfSize:(CGFloat)s weight:(NSFontWeight)w;
+ (NSFont *)monospacedSystemFontOfSize:(CGFloat)s weight:(NSFontWeight)w;
+ (NSFont *)monospacedDigitSystemFontOfSize:(CGFloat)s weight:(NSFontWeight)w;
+ (NSFont *)fontWithName:(NSString *)n size:(CGFloat)s;
+ (CGFloat)systemFontSize;
@property (readonly) CGFloat pointSize;
@end

@interface NSColor : NSObject
+ (NSColor *)colorWithRed:(CGFloat)r green:(CGFloat)g blue:(CGFloat)b alpha:(CGFloat)a;
+ (NSColor *)colorWithWhite:(CGFloat)w alpha:(CGFloat)a;
+ (NSColor *)blackColor;
+ (NSColor *)whiteColor;
+ (NSColor *)redColor;
+ (NSColor *)blueColor;
+ (NSColor *)systemBlueColor;
+ (NSColor *)secondaryLabelColor;
+ (NSColor *)windowBackgroundColor;
- (void)set;
- (void)setFill;
- (void)setStroke;
@end

@interface NSView : NSResponder
- (instancetype)initWithFrame:(NSRect)frame;
@property NSRect frame;
@property (readonly) NSRect bounds;
- (void)setFrameOrigin:(NSPoint)p;
- (void)setFrameSize:(NSSize)s;
- (void)addSubview:(NSView *)v;
- (void)removeFromSuperview;
@property (readonly, copy) NSArray<NSView *> *subviews;
@property (readonly) NSView *superview;
@property (readonly) NSWindow *window;
@property (getter=isHidden) BOOL hidden;
@property NSAutoresizingMaskOptions autoresizingMask;
@property (readonly, getter=isFlipped) BOOL flipped;
@property BOOL needsDisplay;
@property NSInteger tag;
- (void)drawRect:(NSRect)r;
- (NSPoint)convertPoint:(NSPoint)p fromView:(NSView *)v;
- (__kindof NSView *)viewWithTag:(NSInteger)t;
@end

@interface NSControl : NSView
@property (copy) NSString *stringValue;
@property int intValue;
@property NSInteger integerValue;
@property double doubleValue;
@property (getter=isEnabled) BOOL enabled;
@property (strong) NSFont *font;
@property NSTextAlignment alignment;
@property (weak) id target;
@property SEL action;
- (void)sizeToFit;
- (void)performClick:(id)sender;
@end

@interface NSButton : NSControl
+ (instancetype)buttonWithTitle:(NSString *)title target:(id)target action:(SEL)action;
+ (instancetype)checkboxWithTitle:(NSString *)title target:(id)target action:(SEL)action;
+ (instancetype)radioButtonWithTitle:(NSString *)title target:(id)target action:(SEL)action;
@property (copy) NSString *title;
@property NSBezelStyle bezelStyle;
@property NSControlStateValue state;
@property (copy) NSString *keyEquivalent;
- (void)setButtonType:(NSButtonType)t;
@end

@protocol NSTextFieldDelegate <NSObject>
@optional
- (void)controlTextDidChange:(NSNotification *)n;
@end
@interface NSTextField : NSControl
+ (instancetype)labelWithString:(NSString *)s;
+ (instancetype)textFieldWithString:(NSString *)s;
@property (getter=isEditable) BOOL editable;
@property (getter=isSelectable) BOOL selectable;
@property (getter=isBezeled) BOOL bezeled;
@property (getter=isBordered) BOOL bordered;
@property BOOL drawsBackground;
@property (strong) NSColor *textColor;
@property (copy) NSString *placeholderString;
@property (weak) id<NSTextFieldDelegate> delegate;
@end

@protocol NSWindowDelegate <NSObject>
@optional
- (BOOL)windowShouldClose:(NSWindow *)w;
- (void)windowWillClose:(NSNotification *)n;
- (void)windowDidResize:(NSNotification *)n;
@end
@interface NSWindow : NSResponder
- (instancetype)initWithContentRect:(NSRect)r styleMask:(NSWindowStyleMask)s backing:(NSBackingStoreType)b defer:(BOOL)d;
@property (copy) NSString *title;
@property (strong) __kindof NSView *contentView;
@property (weak) id<NSWindowDelegate> delegate;
@property (readonly) NSRect frame;
@property (readonly, getter=isVisible) BOOL visible;
@property BOOL releasedWhenClosed;
@property NSSize minSize;
@property NSSize contentMinSize;
@property (strong) NSColor *backgroundColor;
- (void)makeKeyAndOrderFront:(id)sender;
- (void)orderFront:(id)sender;
- (void)orderOut:(id)sender;
- (void)center;
- (void)close;
- (void)performClose:(id)sender;
- (void)setContentSize:(NSSize)s;
- (void)setFrame:(NSRect)r display:(BOOL)d;
- (BOOL)makeFirstResponder:(NSResponder *)r;
@end

@interface NSMenuItem : NSObject
+ (NSMenuItem *)separatorItem;
- (instancetype)initWithTitle:(NSString *)t action:(SEL)a keyEquivalent:(NSString *)k;
@property (copy) NSString *title;
@property SEL action;
@property (weak) id target;
@property (copy) NSString *keyEquivalent;
@property NSEventModifierFlags keyEquivalentModifierMask;
@property (strong) NSMenu *submenu;
@property NSInteger tag;
@property (getter=isEnabled) BOOL enabled;
@property NSControlStateValue state;
@end
@interface NSMenu : NSObject
- (instancetype)initWithTitle:(NSString *)t;
- (void)addItem:(NSMenuItem *)i;
- (NSMenuItem *)addItemWithTitle:(NSString *)t action:(SEL)a keyEquivalent:(NSString *)k;
@property (readonly, copy) NSArray<NSMenuItem *> *itemArray;
@property (copy) NSString *title;
@end

@protocol NSApplicationDelegate <NSObject>
@optional
- (void)applicationWillFinishLaunching:(NSNotification *)n;
- (void)applicationDidFinishLaunching:(NSNotification *)n;
- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(id)sender;
- (NSApplicationTerminateReply)applicationShouldTerminate:(id)sender;
- (void)applicationWillTerminate:(NSNotification *)n;
@end
@interface NSApplication : NSResponder
+ (NSApplication *)sharedApplication;
@property (weak) id<NSApplicationDelegate> delegate;
@property (strong) NSMenu *mainMenu;
@property (readonly, copy) NSArray<NSWindow *> *windows;
- (BOOL)setActivationPolicy:(NSApplicationActivationPolicy)p;
- (void)activateIgnoringOtherApps:(BOOL)f;
- (void)run;
- (void)stop:(id)sender;
- (void)terminate:(id)sender;
- (void)orderFrontStandardAboutPanel:(id)sender;
@end
extern NSApplication *NSApp;
int NSApplicationMain(int argc, const char *argv[]);

@interface NSAlert : NSObject
@property (copy) NSString *messageText;
@property (copy) NSString *informativeText;
@property NSAlertStyle alertStyle;
- (id)addButtonWithTitle:(NSString *)t;
- (NSModalResponse)runModal;
@end

@interface NSEvent : NSObject
@property (readonly) NSPoint locationInWindow;
@property (readonly) NSInteger clickCount;
@end
@interface NSBezierPath : NSObject
+ (NSBezierPath *)bezierPathWithRect:(NSRect)r;
+ (NSBezierPath *)bezierPathWithOvalInRect:(NSRect)r;
+ (NSBezierPath *)bezierPathWithRoundedRect:(NSRect)r xRadius:(CGFloat)x yRadius:(CGFloat)y;
+ (void)fillRect:(NSRect)r;
- (void)fill;
- (void)stroke;
@property CGFloat lineWidth;
@end
void NSRectFill(NSRect r);
void NSBeep(void);
