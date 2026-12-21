// Announcements for screen readers: nothing listens under Machdock.
public protocol _AccessibilityNotifications {}
extension _AccessibilityNotifications { public func post() {} }
public enum AccessibilityNotification {
    public struct Announcement: _AccessibilityNotifications { let text: String; public init(_ announcement: String) { text = announcement } }
    public struct LayoutChanged: _AccessibilityNotifications { public init(_ element: Any? = nil) {} }
    public struct ScreenChanged: _AccessibilityNotifications { public init(_ element: Any? = nil) {} }
    public struct PageScrolled: _AccessibilityNotifications { public init(_ announcement: String) {} }
}
