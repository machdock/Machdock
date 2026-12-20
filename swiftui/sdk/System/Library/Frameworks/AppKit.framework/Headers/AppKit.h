#pragma once
#include <Foundation/Foundation.h>
typedef struct NSEdgeInsets { CGFloat top, left, bottom, right; } NSEdgeInsets;
@interface NSColor : NSObject
+ (nonnull NSColor *)colorWithSRGBRed:(CGFloat)red green:(CGFloat)green blue:(CGFloat)blue alpha:(CGFloat)alpha;
+ (nullable NSColor *)colorNamed:(nonnull NSString *)name bundle:(nullable NSBundle *)bundle __attribute__((swift_name("wmNamed(_:_:)")));
- (nullable NSColor *)sRGBColor __attribute__((swift_name("usingSRGB()")));
@property (readonly) CGFloat redComponent;
@property (readonly) CGFloat greenComponent;
@property (readonly) CGFloat blueComponent;
@property (readonly) CGFloat alphaComponent;
@property (readonly, nonnull) CGColorRef CGColor __attribute__((swift_name("cgColor")));
+ (nullable NSColor *)colorWithCGColor:(nonnull CGColorRef)c __attribute__((swift_name("wmFrom(cg:)")));
@end
@class NSMenu, NSWindow, NSView, NSViewController, NSEvent, NSImage;
@interface NSFont : NSObject
@end
@interface NSMenuItem : NSObject
- (nonnull instancetype)initWithTitle:(nonnull NSString *)string action:(nullable SEL)selector keyEquivalent:(nonnull NSString *)charCode;
+ (nonnull NSMenuItem *)separatorItem __attribute__((swift_name("separator()")));
@property (nullable, weak) id target;
@property (nullable, strong) NSMenu *submenu;
@property (nonnull, copy) NSString *title;
@property (getter=isEnabled) BOOL enabled;
@property NSInteger state __attribute__((swift_name("wmState")));
@property NSUInteger keyEquivalentModifierMask __attribute__((swift_name("wmModifiers")));
@property NSInteger tag;
@property (nullable, strong) NSImage *image;
+ (nonnull NSMenuItem *)sectionHeaderWithTitle:(nonnull NSString *)title __attribute__((swift_name("wmHeader(_:)")));
@end
@interface NSMenu : NSObject
- (nonnull instancetype)initWithTitle:(nonnull NSString *)title;
- (void)addItem:(nonnull NSMenuItem *)newItem;
- (void)removeAllItems;
- (void)removeItemAtIndex:(NSInteger)index __attribute__((swift_name("wmRemove(at:)")));
@property BOOL autoenablesItems;
@property (nullable, weak) id delegate;
@property (readonly) NSInteger numberOfItems;
@end
@protocol NSApplicationDelegate <NSObject>
@end
@interface NSStoryboard : NSObject
- (nullable id)instantiateInitialController __attribute__((swift_name("wmInitial()")));
@end
typedef enum __attribute__((enum_extensibility(open))) NSCompositingOperation : NSUInteger { NSCompositingOperationClear } NSCompositingOperation;
typedef float NSLayoutPriority __attribute__((swift_wrapper(struct)));
void NSRectFillUsingOperation(CGRect rect, NSCompositingOperation op);
void NSBeep(void);
@interface NSEvent : NSObject
@property (readonly, copy, nullable) NSString *charactersIgnoringModifiers;
@property (readonly, class) NSUInteger modifierFlags __attribute__((swift_name("wmModifiers")));
@end
@interface NSSound : NSObject
@end
@interface NSScreen : NSObject
@end
@interface NSResponder : NSObject
- (nonnull instancetype)init;
- (nullable instancetype)initWithCoder:(nonnull NSCoder *)coder;
@end
@interface NSView : NSResponder
- (nonnull instancetype)initWithFrame:(CGRect)frame;
@property CGRect frame;
@property BOOL needsDisplay;
@property BOOL needsLayout;
@property BOOL needsUpdateConstraints;
- (void)invalidateIntrinsicContentSize;
- (void)addSubview:(nonnull NSView *)view;
- (void)removeFromSuperview;
@property NSUInteger autoresizingMask __attribute__((swift_name("wmResizing")));
@property (readonly) CGRect bounds;
@property (readonly) CGSize intrinsicContentSize;
@property (readonly) CGSize fittingSize;
@property (readonly, weak, nullable) NSWindow *window;
@property (readonly, weak, nullable) NSView *superview;
- (void)viewDidMoveToWindow;
- (void)layout;
@property (getter=isHidden) BOOL hidden;
@end
@interface NSViewController : NSResponder
- (nonnull instancetype)initWithNibName:(nullable NSString *)name bundle:(nullable NSBundle *)bundle __attribute__((objc_designated_initializer));
- (nullable instancetype)initWithCoder:(nonnull NSCoder *)coder __attribute__((objc_designated_initializer));
@property (strong, nonnull) NSView *view;
- (void)viewDidLoad;
- (void)viewDidAppear;
- (void)viewWillDisappear;
- (void)loadView;
- (void)viewWillAppear;
- (void)viewDidLayout;
- (void)viewDidDisappear;
@property CGSize preferredContentSize;
@end
typedef NSInteger NSWindowLevel __attribute__((swift_name("NSWindow.Level"))) __attribute__((swift_wrapper(struct)));
@interface NSWindow : NSResponder
@property (nonnull, copy) NSString *title;
- (nonnull instancetype)initWithContentRect:(CGRect)contentRect styleMask:(NSUInteger)style backing:(NSUInteger)backing defer:(BOOL)flag __attribute__((swift_name("init(wmRect:style:backing:defer:)")));
@property NSUInteger styleMask __attribute__((swift_name("wmStyle")));
@property (nullable, strong) NSViewController *contentViewController;
@property (nullable, strong) NSView *contentView;
@property (nullable, weak) id delegate;
@property BOOL titlebarAppearsTransparent;
@property NSInteger titleVisibility __attribute__((swift_name("wmTitleVisibility")));
@property (getter=isReleasedWhenClosed) BOOL releasedWhenClosed;
@property (readonly, getter=isVisible) BOOL visible;
@property (readonly, getter=isKeyWindow) BOOL keyWindow;
@property (nullable, readonly) NSUndoManager *undoManager __attribute__((swift_name("wmUndo")));
@property (readonly, nullable) NSWindow *sheetParent;
@property CGSize contentMinSize;
@property CGRect frame __attribute__((swift_name("wmFrame")));
- (void)setContentSize:(CGSize)size;
- (void)center;
- (void)close;
- (void)orderOut:(nullable id)sender;
- (void)makeKeyAndOrderFront:(nullable id)sender;
- (void)beginSheet:(nonnull NSWindow *)sheet completionHandler:(void (^ _Nullable)(NSInteger code))handler __attribute__((swift_name("wmBegin(sheet:done:)")));
- (void)endSheet:(nonnull NSWindow *)sheet;
@end
@interface NSImage : NSObject
+ (nonnull NSImage *)wmImageInBundle:(nonnull NSBundle *)bundle name:(nonnull NSString *)name __attribute__((swift_name("wmImage(in:name:)")));
- (nonnull instancetype)initCopying:(nonnull NSImage *)image;
@property CGSize size;
- (nonnull instancetype)initWithCGImage:(nonnull CGImageRef)image size:(CGSize)size __attribute__((swift_name("init(wmCG:size:)")));
@end
@interface NSApplication : NSResponder
+ (nonnull NSApplication *)sharedApplication __attribute__((swift_name("wmShared()")));
@property (nullable, weak) id delegate;
@property (nullable, strong) NSMenu *mainMenu;
@property (nullable, strong) NSMenu *windowsMenu;
@property (nullable, readonly, weak) NSWindow *keyWindow;
- (void)run;
- (void)terminate:(nullable id)sender;
- (void)orderFrontStandardAboutPanel:(nullable id)sender;
- (void)hide:(nullable id)sender;
- (BOOL)setActivationPolicy:(NSInteger)policy;
- (void)activateIgnoringOtherApps:(BOOL)flag;
@end
@interface NSPopover : NSResponder
- (nonnull instancetype)init;
@property (nullable, weak) id delegate;
@property (nullable, strong) NSViewController *contentViewController;
@property NSInteger behavior __attribute__((swift_name("wmBehavior")));
@property CGSize contentSize;
@property (readonly, getter=isShown) BOOL shown;
- (void)showRelativeToRect:(CGRect)positioningRect ofView:(nonnull NSView *)positioningView preferredEdge:(NSUInteger)preferredEdge __attribute__((swift_name("wmShow(_:of:edge:)")));
- (void)close;
@end
@interface NSStatusBarButton : NSView
@property (nonnull, copy) NSString *title;
@property (nullable, strong) NSImage *image;
@property (nullable, weak) id target;
@property (nullable) SEL action;
@property NSUInteger imagePosition __attribute__((swift_name("wmImagePosition")));
@end
@interface NSStatusItem : NSObject
@property (nullable, readonly, strong) NSStatusBarButton *button;
@property (nullable, strong) NSMenu *menu;
@end
@interface NSStatusBar : NSObject
+ (nonnull NSStatusBar *)systemStatusBar __attribute__((swift_name("wmSystem()")));
- (nonnull NSStatusItem *)statusItemWithLength:(CGFloat)length;
- (void)removeStatusItem:(nonnull NSStatusItem *)item;
@end
@interface NSSavePanel : NSObject
+ (nonnull NSSavePanel *)savePanel __attribute__((swift_name("wmSave()")));
@property (nullable, readonly, copy) NSURL *URL;
@property (nullable, copy) NSURL *directoryURL;
@property (nonnull, copy) NSString *nameFieldStringValue;
@property (nullable, copy) NSArray *allowedFileTypes;
- (NSInteger)runModal;
@end
@interface NSOpenPanel : NSSavePanel
+ (nonnull NSOpenPanel *)openPanel __attribute__((swift_name("wmOpen()")));
@property (readonly, copy, nonnull) NSArray *URLs;
@property BOOL canChooseDirectories;
@property BOOL canChooseFiles;
@property BOOL allowsMultipleSelection;
@end
@interface NSWorkspace : NSObject
+ (nonnull NSWorkspace *)sharedWorkspace __attribute__((swift_name("wmShared()")));
- (BOOL)openURL:(nonnull NSURL *)url;
@end
void NSRectClip(CGRect rect);
void NSFrameRectWithWidthUsingOperation(CGRect rect, CGFloat width, NSCompositingOperation op);
