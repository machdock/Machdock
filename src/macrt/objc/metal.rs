//! Metal without a graphics card: programs get objects they can talk to, nothing is drawn.
//! Views that only decorate with Metal stay empty instead of ending the program.

use super::sysfw::{call1, copy_block, later, make, one, prop, props, set_prop, zero};
use super::*;

fn f(p: *const ()) -> usize {
    p as usize
}
extern "sysv64" fn device() -> Id {
    retain(found2::shared("metalDevice", || create_instance(host_class("WMMetalDevice"), 0)))
}
extern "sysv64" fn devices() -> Id {
    let d = device();
    let a = foundation::new_array(&[d]);
    release(d);
    a
}
extern "sysv64" fn dev_name(_o: Id, _s: Sel) -> Id {
    foundation::str_ar("Machdock")
}
/// `new…` methods hand over an owned object.
extern "sysv64" fn fresh(_o: Id, _s: Sel) -> Id {
    create_instance(host_class("WMMetalObject"), 0)
}
extern "sysv64" fn borrowed(_o: Id, _s: Sel) -> Id {
    make("WMMetalObject")
}
extern "sysv64" fn me(o: Id, _s: Sel) -> Id {
    o
}
/// Memory of a buffer; goes away with its object.
struct Bytes(usize, usize);
impl Drop for Bytes {
    fn drop(&mut self) {
        shims::misc::s_free(self.0 as *mut u8);
    }
}
fn buffer(n: usize) -> (Id, usize) {
    let o = create_instance(host_class("WMMetalObject"), 0);
    let p = shims::misc::s_malloc(n.max(16)) as usize;
    if p != 0 {
        // SAFETY: fresh block of that size.
        unsafe { std::ptr::write_bytes(p as *mut u8, 0, n.max(16)) };
    }
    found2::set_any(o, Bytes(p, n));
    (o, p)
}
extern "sysv64" fn buf_length(_o: Id, _s: Sel, n: usize, _opt: usize) -> Id {
    buffer(n).0
}
extern "sysv64" fn buf_bytes(_o: Id, _s: Sel, p: *const u8, n: usize, _opt: usize) -> Id {
    let (o, q) = buffer(n);
    if q != 0 && !p.is_null() {
        // SAFETY: both blocks hold n bytes.
        unsafe { std::ptr::copy_nonoverlapping(p, q as *mut u8, n) };
    }
    o
}
extern "sysv64" fn contents(o: Id, _s: Sel) -> usize {
    found2::any(o, |b: &mut Bytes| b.0).unwrap_or(0)
}
extern "sysv64" fn length(o: Id, _s: Sel) -> usize {
    found2::any(o, |b: &mut Bytes| b.1).unwrap_or(0)
}
extern "sysv64" fn done(o: Id, _s: Sel, b: usize) {
    if b != 0 {
        let b = copy_block(b);
        later(move || {
            call1(b, o);
        });
    }
}
extern "sysv64" fn view_init(o: Id, _s: Sel, r: Rect, d: Id) -> Id {
    let o = send_id_rect(o, sel!("initWithFrame:"), r);
    if d != 0 {
        set_prop(o, "device", d);
    }
    o
}
extern "sysv64" fn view_device(o: Id, _s: Sel) -> Id {
    prop(o, "device")
}

pub fn extend(d: &mut Vec<ClassDef>) {
    let new: &[(&'static str, usize)] = &[
        ("newCommandQueue", crate::macrt::arm::sig::note(file!(), stringify!(fresh), fresh as *const () as usize)),
        ("newCommandQueueWithMaxCommandBufferCount:", crate::macrt::arm::sig::note(file!(), stringify!(fresh), fresh as *const () as usize)),
        ("newDefaultLibrary", crate::macrt::arm::sig::note(file!(), stringify!(fresh), fresh as *const () as usize)),
        ("newDefaultLibraryWithBundle:error:", crate::macrt::arm::sig::note(file!(), stringify!(fresh), fresh as *const () as usize)),
        ("newLibraryWithSource:options:error:", crate::macrt::arm::sig::note(file!(), stringify!(fresh), fresh as *const () as usize)),
        ("newLibraryWithURL:error:", crate::macrt::arm::sig::note(file!(), stringify!(fresh), fresh as *const () as usize)),
        ("newLibraryWithData:error:", crate::macrt::arm::sig::note(file!(), stringify!(fresh), fresh as *const () as usize)),
        ("newFunctionWithName:", crate::macrt::arm::sig::note(file!(), stringify!(fresh), fresh as *const () as usize)),
        ("newFunctionWithName:constantValues:error:", crate::macrt::arm::sig::note(file!(), stringify!(fresh), fresh as *const () as usize)),
        ("newTextureWithDescriptor:", crate::macrt::arm::sig::note(file!(), stringify!(fresh), fresh as *const () as usize)),
        ("newTextureViewWithPixelFormat:", crate::macrt::arm::sig::note(file!(), stringify!(fresh), fresh as *const () as usize)),
        ("newSamplerStateWithDescriptor:", crate::macrt::arm::sig::note(file!(), stringify!(fresh), fresh as *const () as usize)),
        ("newDepthStencilStateWithDescriptor:", crate::macrt::arm::sig::note(file!(), stringify!(fresh), fresh as *const () as usize)),
        ("newRenderPipelineStateWithDescriptor:error:", crate::macrt::arm::sig::note(file!(), stringify!(fresh), fresh as *const () as usize)),
        ("newComputePipelineStateWithFunction:error:", crate::macrt::arm::sig::note(file!(), stringify!(fresh), fresh as *const () as usize)),
        ("newFence", crate::macrt::arm::sig::note(file!(), stringify!(fresh), fresh as *const () as usize)),
        ("newEvent", crate::macrt::arm::sig::note(file!(), stringify!(fresh), fresh as *const () as usize)),
        ("newSharedEvent", crate::macrt::arm::sig::note(file!(), stringify!(fresh), fresh as *const () as usize)),
        ("newHeapWithDescriptor:", crate::macrt::arm::sig::note(file!(), stringify!(fresh), fresh as *const () as usize)),
        ("newBufferWithLength:options:", crate::macrt::arm::sig::note(file!(), stringify!(buf_length), buf_length as *const () as usize)),
        ("newBufferWithBytes:length:options:", crate::macrt::arm::sig::note(file!(), stringify!(buf_bytes), buf_bytes as *const () as usize)),
        ("name", crate::macrt::arm::sig::note(file!(), stringify!(dev_name), dev_name as *const () as usize)),
        ("label", crate::macrt::arm::sig::note(file!(), stringify!(dev_name), dev_name as *const () as usize)),
        ("supportsFamily:", crate::macrt::arm::sig::note(file!(), stringify!(zero), zero as *const () as usize)),
        ("supportsFeatureSet:", crate::macrt::arm::sig::note(file!(), stringify!(zero), zero as *const () as usize)),
        ("supportsTextureSampleCount:", crate::macrt::arm::sig::note(file!(), stringify!(one), one as *const () as usize)),
        ("device", crate::macrt::arm::sig::note(file!(), stringify!(device_ar), device_ar as *const () as usize)),
    ];
    let more: &[(&'static str, usize)] = &[
        ("commandBuffer", crate::macrt::arm::sig::note(file!(), stringify!(borrowed), borrowed as *const () as usize)),
        ("commandBufferWithUnretainedReferences", crate::macrt::arm::sig::note(file!(), stringify!(borrowed), borrowed as *const () as usize)),
        ("renderCommandEncoderWithDescriptor:", crate::macrt::arm::sig::note(file!(), stringify!(borrowed), borrowed as *const () as usize)),
        ("computeCommandEncoder", crate::macrt::arm::sig::note(file!(), stringify!(borrowed), borrowed as *const () as usize)),
        ("blitCommandEncoder", crate::macrt::arm::sig::note(file!(), stringify!(borrowed), borrowed as *const () as usize)),
        ("colorAttachments", crate::macrt::arm::sig::note(file!(), stringify!(me), me as *const () as usize)),
        ("depthAttachment", crate::macrt::arm::sig::note(file!(), stringify!(me), me as *const () as usize)),
        ("stencilAttachment", crate::macrt::arm::sig::note(file!(), stringify!(me), me as *const () as usize)),
        ("attributes", crate::macrt::arm::sig::note(file!(), stringify!(me), me as *const () as usize)),
        ("layouts", crate::macrt::arm::sig::note(file!(), stringify!(me), me as *const () as usize)),
        ("vertexBuffers", crate::macrt::arm::sig::note(file!(), stringify!(me), me as *const () as usize)),
        ("fragmentBuffers", crate::macrt::arm::sig::note(file!(), stringify!(me), me as *const () as usize)),
        ("objectAtIndexedSubscript:", crate::macrt::arm::sig::note(file!(), stringify!(me), me as *const () as usize)),
        ("addCompletedHandler:", crate::macrt::arm::sig::note(file!(), stringify!(done), done as *const () as usize)),
        ("addScheduledHandler:", crate::macrt::arm::sig::note(file!(), stringify!(done), done as *const () as usize)),
        ("contents", crate::macrt::arm::sig::note(file!(), stringify!(contents), contents as *const () as usize)),
        ("length", crate::macrt::arm::sig::note(file!(), stringify!(length), length as *const () as usize)),
    ];
    let quiet: Vec<(&'static str, usize)> = [
        "commit", "endEncoding", "enqueue", "presentDrawable:", "presentDrawable:atTime:", "waitUntilCompleted", "waitUntilScheduled", "setRenderPipelineState:",
        "setComputePipelineState:", "setVertexBuffer:offset:atIndex:", "setVertexBytes:length:atIndex:", "setFragmentBuffer:offset:atIndex:", "setFragmentBytes:length:atIndex:",
        "setVertexBufferOffset:atIndex:", "setFragmentTexture:atIndex:", "setVertexTexture:atIndex:", "setFragmentSamplerState:atIndex:", "setTexture:atIndex:", "setBuffer:offset:atIndex:",
        "setBytes:length:atIndex:", "drawPrimitives:vertexStart:vertexCount:", "drawPrimitives:vertexStart:vertexCount:instanceCount:",
        "drawIndexedPrimitives:indexCount:indexType:indexBuffer:indexBufferOffset:", "replaceRegion:mipmapLevel:withBytes:bytesPerRow:", "didModifyRange:", "setLabel:",
        "pushDebugGroup:", "popDebugGroup", "setObject:atIndexedSubscript:", "dispatchThreadgroups:threadsPerThreadgroup:", "setScissorRect:", "setViewport:", "setCullMode:",
        "setTriangleFillMode:", "setDepthStencilState:", "error",
    ]
    .into_iter()
    .map(|n| (n, crate::macrt::arm::sig::note(file!(), stringify!(zero), zero as *const () as usize)))
    .collect();
    let add = appkit::more::add;
    add(d, "WMMetalObject", "NSObject", &[], new);
    add(d, "WMMetalObject", "NSObject", &[], more);
    add(d, "WMMetalObject", "NSObject", &[], &quiet);
    props(
        d,
        "WMMetalObject",
        "NSObject",
        &[
            ("vertexFunction fragmentFunction vertexDescriptor texture resolveTexture sAddressModeObject", 'o'),
            ("pixelFormat width height depth mipmapLevelCount sampleCount rasterSampleCount usage storageMode loadAction storeAction offset format bufferIndex stride stepFunction stepRate sourceRGBBlendFactor destinationRGBBlendFactor rgbBlendOperation alphaBlendOperation sourceAlphaBlendFactor destinationAlphaBlendFactor minFilter magFilter mipFilter sAddressMode tAddressMode status textureType depthAttachmentPixelFormat stencilAttachmentPixelFormat maxTotalThreadsPerThreadgroup threadExecutionWidth", 'i'),
            ("blendingEnabled", 'b'),
            ("clearDepth", 'f'),
        ],
    );
    add(d, "WMMetalDevice", "WMMetalObject", &[], &[]);
    for c in ["MTLRenderPipelineDescriptor", "MTLTextureDescriptor", "MTLVertexDescriptor", "MTLRenderPassDescriptor", "MTLSamplerDescriptor", "MTLDepthStencilDescriptor", "MTLCompileOptions"] {
        add(d, c, "WMMetalObject", &[("renderPassDescriptor", crate::macrt::arm::sig::note(file!(), stringify!(desc), desc as *const () as usize)), ("vertexDescriptor", crate::macrt::arm::sig::note(file!(), stringify!(desc), desc as *const () as usize)), ("texture2DDescriptorWithPixelFormat:width:height:mipmapped:", crate::macrt::arm::sig::note(file!(), stringify!(desc), desc as *const () as usize))], &[]);
    }
    add(d, "MTKView", "NSView", &[], &[
        ("initWithFrame:device:", crate::macrt::arm::sig::note(file!(), stringify!(view_init), view_init as *const () as usize)),
        ("currentDrawable", crate::macrt::arm::sig::note(file!(), stringify!(zero), zero as *const () as usize)),
        ("currentRenderPassDescriptor", crate::macrt::arm::sig::note(file!(), stringify!(zero), zero as *const () as usize)),
        ("draw", crate::macrt::arm::sig::note(file!(), stringify!(zero), zero as *const () as usize)),
        ("releaseDrawables", crate::macrt::arm::sig::note(file!(), stringify!(zero), zero as *const () as usize)),
        ("preferredDevice", crate::macrt::arm::sig::note(file!(), stringify!(view_device), view_device as *const () as usize)),
        ("setClearColor:", crate::macrt::arm::sig::note(file!(), stringify!(zero), zero as *const () as usize)),
        ("setDrawableSize:", crate::macrt::arm::sig::note(file!(), stringify!(zero), zero as *const () as usize)),
    ]);
    props(d, "MTKView", "NSView", &[
        ("device delegate colorspace", 'o'),
        ("colorPixelFormat depthStencilPixelFormat sampleCount preferredFramesPerSecond", 'i'),
        ("paused enableSetNeedsDisplay framebufferOnly autoResizeDrawable presentsWithTransaction", 'b'),
    ]);
}
extern "sysv64" fn device_ar(_o: Id, _s: Sel) -> Id {
    ar(device())
}
extern "sysv64" fn desc(c: usize, _s: Sel) -> Id {
    ar(create_instance(c, 0))
}

pub fn symbol(name: &str) -> Option<usize> {
    Some(match name {
        "MTLCreateSystemDefaultDevice" | "CGDirectDisplayCopyCurrentMetalDevice" => crate::macrt::arm::sig::note(file!(), stringify!(device), device as *const () as usize),
        "MTLCopyAllDevices" => crate::macrt::arm::sig::note(file!(), stringify!(devices), devices as *const () as usize),
        _ => return None,
    })
}
