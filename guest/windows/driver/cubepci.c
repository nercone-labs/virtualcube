/*
 * cubepci: the Windows driver of the CUBE PCIe device (VirtualCUBE).
 *
 * A thin KMDF driver: the guest agent does the protocol in user mode. The driver maps the
 * register BAR for itself and the shared memory BAR into the agent's processes, passes
 * register reads and writes through, and completes a waiting request on each interrupt
 * (MSI-X, or the INTx line when MSI-X is not available).
 */
#include <ntddk.h>
#include <wdf.h>
#include "cube_ioctl.h"

#define CUBE_REG_IRQ_STATUS 0x28
#define CUBE_TAG 'ebuC'

typedef struct _DEVICE_CONTEXT {
    PULONG Regs;
    SIZE_T RegsLength;
    PVOID Shm;
    SIZE_T ShmLength;
    WDFQUEUE WaitQueue;
    WDFSPINLOCK Lock;
    WDFWAITLOCK MapLock; /* serializes IOCTL_CUBE_MAP_SHM, which may not run twice at once */
    LONG PendingCauses;
} DEVICE_CONTEXT, *PDEVICE_CONTEXT;
WDF_DECLARE_CONTEXT_TYPE_WITH_NAME(DEVICE_CONTEXT, DeviceGetContext)

typedef struct _FILE_CONTEXT {
    PMDL Mdl;
    PVOID UserAddress;
    SIZE_T Size; /* of this mapping, which outlives a re-mapping of the BAR */
} FILE_CONTEXT, *PFILE_CONTEXT;
WDF_DECLARE_CONTEXT_TYPE_WITH_NAME(FILE_CONTEXT, FileGetContext)

typedef struct _INTERRUPT_CONTEXT {
    ULONG Causes;
} INTERRUPT_CONTEXT, *PINTERRUPT_CONTEXT;
WDF_DECLARE_CONTEXT_TYPE_WITH_NAME(INTERRUPT_CONTEXT, InterruptGetContext)

DRIVER_INITIALIZE DriverEntry;
EVT_WDF_DRIVER_DEVICE_ADD CubeEvtDeviceAdd;
EVT_WDF_DEVICE_PREPARE_HARDWARE CubeEvtPrepareHardware;
EVT_WDF_DEVICE_RELEASE_HARDWARE CubeEvtReleaseHardware;
EVT_WDF_IO_IN_CALLER_CONTEXT CubeEvtIoInCallerContext;
EVT_WDF_IO_QUEUE_IO_DEVICE_CONTROL CubeEvtIoDeviceControl;
EVT_WDF_FILE_CLEANUP CubeEvtFileCleanup;
EVT_WDF_INTERRUPT_ISR CubeEvtIsr;
EVT_WDF_INTERRUPT_DPC CubeEvtDpc;

NTSTATUS DriverEntry(_In_ PDRIVER_OBJECT DriverObject, _In_ PUNICODE_STRING RegistryPath)
{
    WDF_DRIVER_CONFIG config;
    WDF_DRIVER_CONFIG_INIT(&config, CubeEvtDeviceAdd);
    config.DriverPoolTag = CUBE_TAG;
    return WdfDriverCreate(DriverObject, RegistryPath, WDF_NO_OBJECT_ATTRIBUTES, &config, WDF_NO_HANDLE);
}

NTSTATUS CubeEvtDeviceAdd(_In_ WDFDRIVER Driver, _Inout_ PWDFDEVICE_INIT DeviceInit)
{
    NTSTATUS status;
    WDF_PNPPOWER_EVENT_CALLBACKS pnp;
    WDF_FILEOBJECT_CONFIG fileConfig;
    WDF_OBJECT_ATTRIBUTES attributes;
    WDF_IO_QUEUE_CONFIG queueConfig;
    WDFDEVICE device;
    PDEVICE_CONTEXT ctx;
    DECLARE_CONST_UNICODE_STRING(symlink, CUBE_SYMLINK);
    /* Only LocalSystem and Administrators may open the device, which speaks to the host:
     * cubepci.inf sets that (Security). WdfDeviceInitAssignSDDLString is for control
     * devices and raw PDOs; for this function device WdfDeviceCreate fails with
     * STATUS_INVALID_SECURITY_DESCR. */
    UNREFERENCED_PARAMETER(Driver);

    WDF_PNPPOWER_EVENT_CALLBACKS_INIT(&pnp);
    pnp.EvtDevicePrepareHardware = CubeEvtPrepareHardware;
    pnp.EvtDeviceReleaseHardware = CubeEvtReleaseHardware;
    WdfDeviceInitSetPnpPowerEventCallbacks(DeviceInit, &pnp);

    WDF_FILEOBJECT_CONFIG_INIT(&fileConfig, WDF_NO_EVENT_CALLBACK, WDF_NO_EVENT_CALLBACK, CubeEvtFileCleanup);
    WDF_OBJECT_ATTRIBUTES_INIT_CONTEXT_TYPE(&attributes, FILE_CONTEXT);
    WdfDeviceInitSetFileObjectConfig(DeviceInit, &fileConfig, &attributes);
    WdfDeviceInitSetIoInCallerContextCallback(DeviceInit, CubeEvtIoInCallerContext);

    WDF_OBJECT_ATTRIBUTES_INIT_CONTEXT_TYPE(&attributes, DEVICE_CONTEXT);
    status = WdfDeviceCreate(&DeviceInit, &attributes, &device);
    if (!NT_SUCCESS(status)) {
        return status;
    }
    ctx = DeviceGetContext(device);
    RtlZeroMemory(ctx, sizeof(*ctx));

    status = WdfSpinLockCreate(WDF_NO_OBJECT_ATTRIBUTES, &ctx->Lock);
    if (!NT_SUCCESS(status)) {
        return status;
    }
    WDF_OBJECT_ATTRIBUTES_INIT(&attributes);
    attributes.ParentObject = device;
    status = WdfWaitLockCreate(&attributes, &ctx->MapLock);
    if (!NT_SUCCESS(status)) {
        return status;
    }
    status = WdfDeviceCreateSymbolicLink(device, &symlink);
    if (!NT_SUCCESS(status)) {
        return status;
    }

    WDF_IO_QUEUE_CONFIG_INIT_DEFAULT_QUEUE(&queueConfig, WdfIoQueueDispatchParallel);
    queueConfig.EvtIoDeviceControl = CubeEvtIoDeviceControl;
    status = WdfIoQueueCreate(device, &queueConfig, WDF_NO_OBJECT_ATTRIBUTES, WDF_NO_HANDLE);
    if (!NT_SUCCESS(status)) {
        return status;
    }
    WDF_IO_QUEUE_CONFIG_INIT(&queueConfig, WdfIoQueueDispatchManual);
    return WdfIoQueueCreate(device, &queueConfig, WDF_NO_OBJECT_ATTRIBUTES, &ctx->WaitQueue);
}

NTSTATUS CubeEvtPrepareHardware(_In_ WDFDEVICE Device, _In_ WDFCMRESLIST Raw, _In_ WDFCMRESLIST Translated)
{
    PDEVICE_CONTEXT ctx = DeviceGetContext(Device);
    ULONG count = WdfCmResourceListGetCount(Translated);
    ULONG memoryIndex = 0;
    ULONG i;
    NTSTATUS status;

    for (i = 0; i < count; i++) {
        PCM_PARTIAL_RESOURCE_DESCRIPTOR desc = WdfCmResourceListGetDescriptor(Translated, i);
        if (desc == NULL) {
            continue;
        }
        switch (desc->Type) {
        case CmResourceTypeMemory:
        case CmResourceTypeMemoryLarge: {
            /* BARs come in order: registers, MSI-X table, shared memory. */
            SIZE_T length = (SIZE_T)RtlCmDecodeMemIoResource(desc, NULL);
            if (memoryIndex == 0) {
                ctx->Regs = (PULONG)MmMapIoSpaceEx(desc->u.Memory.Start, length, PAGE_READWRITE | PAGE_NOCACHE);
                ctx->RegsLength = length;
            } else if (memoryIndex == 2) {
                /* RAM on the host side: cached, like any memory. */
                ctx->Shm = MmMapIoSpaceEx(desc->u.Memory.Start, length, PAGE_READWRITE);
                ctx->ShmLength = length;
            }
            memoryIndex++;
            break;
        }
        case CmResourceTypeInterrupt: {
            WDF_INTERRUPT_CONFIG config;
            WDF_OBJECT_ATTRIBUTES attributes;
            WDFINTERRUPT interrupt; /* owned by the device; WdfInterruptCreate needs somewhere to put it */
            WDF_INTERRUPT_CONFIG_INIT(&config, CubeEvtIsr, CubeEvtDpc);
            config.InterruptTranslated = desc;
            config.InterruptRaw = WdfCmResourceListGetDescriptor(Raw, i);
            WDF_OBJECT_ATTRIBUTES_INIT_CONTEXT_TYPE(&attributes, INTERRUPT_CONTEXT);
            status = WdfInterruptCreate(Device, &config, &attributes, &interrupt);
            if (!NT_SUCCESS(status)) {
                return status;
            }
            break;
        }
        default:
            break;
        }
    }
    if (ctx->Regs == NULL || ctx->RegsLength < CUBE_REGS_SIZE || ctx->Shm == NULL) {
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }
    return STATUS_SUCCESS;
}

NTSTATUS CubeEvtReleaseHardware(_In_ WDFDEVICE Device, _In_ WDFCMRESLIST Translated)
{
    PDEVICE_CONTEXT ctx = DeviceGetContext(Device);
    UNREFERENCED_PARAMETER(Translated);
    if (ctx->Regs != NULL) {
        MmUnmapIoSpace(ctx->Regs, ctx->RegsLength);
        ctx->Regs = NULL;
    }
    if (ctx->Shm != NULL) {
        MmUnmapIoSpace(ctx->Shm, ctx->ShmLength);
        ctx->Shm = NULL;
    }
    return STATUS_SUCCESS;
}

BOOLEAN CubeEvtIsr(_In_ WDFINTERRUPT Interrupt, _In_ ULONG MessageID)
{
    PINTERRUPT_CONTEXT ictx = InterruptGetContext(Interrupt);
    PDEVICE_CONTEXT ctx = DeviceGetContext(WdfInterruptGetDevice(Interrupt));
    WDF_INTERRUPT_INFO info;
    ULONG causes;

    WDF_INTERRUPT_INFO_INIT(&info);
    WdfInterruptGetInfo(Interrupt, &info);
    if (info.MessageSignaled) {
        if (MessageID >= 32) {
            return FALSE;
        }
        causes = 1u << MessageID;
    } else {
        /* A shared line: claim it only when the device has a cause; reading clears it. All
         * ones is what a device that is gone (surprise removal) reads as. */
        if (ctx->Regs == NULL) {
            return FALSE;
        }
        causes = READ_REGISTER_ULONG((PULONG)((PUCHAR)ctx->Regs + CUBE_REG_IRQ_STATUS));
        if (causes == 0 || causes == 0xFFFFFFFF) {
            return FALSE;
        }
    }
    ictx->Causes |= causes;
    WdfInterruptQueueDpcForIsr(Interrupt);
    return TRUE;
}

/* Completes every waiting IOCTL_CUBE_WAIT_IRQ with the pending causes (the first waiter gets
 * them, the others 0). Runs at DISPATCH_LEVEL (from the DPC) or PASSIVE_LEVEL. Output
 * buffers were checked before the requests were queued. */
static VOID CubeCompleteWaiters(_In_ PDEVICE_CONTEXT ctx)
{
    WDFREQUEST request;
    while (NT_SUCCESS(WdfIoQueueRetrieveNextRequest(ctx->WaitQueue, &request))) {
        PULONG out = NULL;
        if (NT_SUCCESS(WdfRequestRetrieveOutputBuffer(request, sizeof(ULONG), (PVOID *)&out, NULL))) {
            *out = (ULONG)InterlockedExchange(&ctx->PendingCauses, 0);
            WdfRequestCompleteWithInformation(request, STATUS_SUCCESS, sizeof(ULONG));
        } else {
            WdfRequestComplete(request, STATUS_BUFFER_TOO_SMALL);
        }
    }
}

VOID CubeEvtDpc(_In_ WDFINTERRUPT Interrupt, _In_ WDFOBJECT AssociatedObject)
{
    PINTERRUPT_CONTEXT ictx = InterruptGetContext(Interrupt);
    PDEVICE_CONTEXT ctx = DeviceGetContext((WDFDEVICE)AssociatedObject);
    ULONG causes;

    WdfInterruptAcquireLock(Interrupt);
    causes = ictx->Causes;
    ictx->Causes = 0;
    WdfInterruptReleaseLock(Interrupt);

    InterlockedOr(&ctx->PendingCauses, (LONG)causes);
    /* Wake every waiter; a cause with no waiter stays pending for the next one. */
    CubeCompleteWaiters(ctx);
}

/* Mapping into a process must happen in that process: IOCTL_CUBE_MAP_SHM is handled here,
 * before the request reaches a queue. */
VOID CubeEvtIoInCallerContext(_In_ WDFDEVICE Device, _In_ WDFREQUEST Request)
{
    WDF_REQUEST_PARAMETERS params;
    PDEVICE_CONTEXT ctx = DeviceGetContext(Device);
    PFILE_CONTEXT fctx;
    CUBE_SHM_MAPPING *out = NULL;
    NTSTATUS status;

    WDF_REQUEST_PARAMETERS_INIT(&params);
    WdfRequestGetParameters(Request, &params);
    if (params.Type != WdfRequestTypeDeviceControl || params.Parameters.DeviceIoControl.IoControlCode != IOCTL_CUBE_MAP_SHM) {
        status = WdfDeviceEnqueueRequest(Device, Request);
        if (!NT_SUCCESS(status)) {
            WdfRequestComplete(Request, status);
        }
        return;
    }

    /* The mapping goes into the requesting process's user space: only for user-mode callers. */
    if (WdfRequestGetRequestorMode(Request) != UserMode) {
        WdfRequestComplete(Request, STATUS_INVALID_DEVICE_REQUEST);
        return;
    }
    fctx = FileGetContext(WdfRequestGetFileObject(Request));
    status = WdfRequestRetrieveOutputBuffer(Request, sizeof(*out), (PVOID *)&out, NULL);
    if (!NT_SUCCESS(status)) {
        WdfRequestComplete(Request, status);
        return;
    }
    /* Two threads of one process asking at once must not both map (and leak a mapping). */
    (VOID)WdfWaitLockAcquire(ctx->MapLock, NULL);
    if (fctx->UserAddress == NULL) {
        if (ctx->Shm == NULL || ctx->ShmLength == 0 || ctx->ShmLength > MAXULONG) {
            WdfWaitLockRelease(ctx->MapLock);
            WdfRequestComplete(Request, STATUS_DEVICE_NOT_READY);
            return;
        }
        fctx->Mdl = IoAllocateMdl(ctx->Shm, (ULONG)ctx->ShmLength, FALSE, FALSE, NULL);
        if (fctx->Mdl == NULL) {
            WdfWaitLockRelease(ctx->MapLock);
            WdfRequestComplete(Request, STATUS_INSUFFICIENT_RESOURCES);
            return;
        }
        MmBuildMdlForNonPagedPool(fctx->Mdl);
        __try {
            fctx->UserAddress = MmMapLockedPagesSpecifyCache(fctx->Mdl, UserMode, MmCached, NULL, FALSE, NormalPagePriority | MdlMappingNoExecute);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            fctx->UserAddress = NULL;
        }
        if (fctx->UserAddress == NULL) {
            IoFreeMdl(fctx->Mdl);
            fctx->Mdl = NULL;
            WdfWaitLockRelease(ctx->MapLock);
            WdfRequestComplete(Request, STATUS_INSUFFICIENT_RESOURCES);
            return;
        }
        fctx->Size = ctx->ShmLength;
    }
    out->Address = (ULONGLONG)(ULONG_PTR)fctx->UserAddress;
    out->Size = fctx->Size;
    WdfWaitLockRelease(ctx->MapLock);
    WdfRequestCompleteWithInformation(Request, STATUS_SUCCESS, sizeof(*out));
}

/* The last handle of a file object closed, in the process that held it: unmap. */
VOID CubeEvtFileCleanup(_In_ WDFFILEOBJECT FileObject)
{
    PFILE_CONTEXT fctx = FileGetContext(FileObject);
    if (fctx->UserAddress != NULL) {
        MmUnmapLockedPages(fctx->UserAddress, fctx->Mdl);
        fctx->UserAddress = NULL;
    }
    if (fctx->Mdl != NULL) {
        IoFreeMdl(fctx->Mdl);
        fctx->Mdl = NULL;
    }
}

VOID CubeEvtIoDeviceControl(_In_ WDFQUEUE Queue, _In_ WDFREQUEST Request, _In_ size_t OutputLength, _In_ size_t InputLength, _In_ ULONG IoControlCode)
{
    PDEVICE_CONTEXT ctx = DeviceGetContext(WdfIoQueueGetDevice(Queue));
    NTSTATUS status = STATUS_INVALID_DEVICE_REQUEST;
    ULONG_PTR information = 0;
    UNREFERENCED_PARAMETER(OutputLength);
    UNREFERENCED_PARAMETER(InputLength);

    if (ctx->Regs == NULL && IoControlCode != IOCTL_CUBE_WAIT_IRQ) {
        WdfRequestComplete(Request, STATUS_DEVICE_NOT_READY);
        return;
    }

    switch (IoControlCode) {
    case IOCTL_CUBE_READ_REG: {
        PULONG in = NULL, out = NULL;
        status = WdfRequestRetrieveInputBuffer(Request, sizeof(ULONG), (PVOID *)&in, NULL);
        if (NT_SUCCESS(status)) {
            status = WdfRequestRetrieveOutputBuffer(Request, sizeof(ULONG), (PVOID *)&out, NULL);
        }
        if (NT_SUCCESS(status)) {
            ULONG offset = *in;
            if (offset % 4 != 0 || offset >= CUBE_REGS_SIZE) {
                status = STATUS_INVALID_PARAMETER;
            } else {
                *out = READ_REGISTER_ULONG((PULONG)((PUCHAR)ctx->Regs + offset));
                information = sizeof(ULONG);
            }
        }
        break;
    }
    case IOCTL_CUBE_WRITE_REG: {
        CUBE_WRITE_REG *in = NULL;
        status = WdfRequestRetrieveInputBuffer(Request, sizeof(*in), (PVOID *)&in, NULL);
        if (NT_SUCCESS(status)) {
            if (in->Offset % 4 != 0 || in->Offset >= CUBE_REGS_SIZE) {
                status = STATUS_INVALID_PARAMETER;
            } else {
                WRITE_REGISTER_ULONG((PULONG)((PUCHAR)ctx->Regs + in->Offset), in->Value);
            }
        }
        break;
    }
    case IOCTL_CUBE_WAIT_IRQ: {
        PULONG out = NULL;
        ULONG pending;
        /* Check the buffer before taking the causes, so a bad request loses none. */
        status = WdfRequestRetrieveOutputBuffer(Request, sizeof(ULONG), (PVOID *)&out, NULL);
        if (!NT_SUCCESS(status)) {
            break;
        }
        pending = (ULONG)InterlockedExchange(&ctx->PendingCauses, 0);
        if (pending != 0) {
            *out = pending;
            information = sizeof(ULONG);
            break;
        }
        status = WdfRequestForwardToIoQueue(Request, ctx->WaitQueue);
        if (NT_SUCCESS(status)) {
            /* An interrupt between the check above and the forward found no waiter: its
             * causes are pending, so complete the waiter now rather than at the next one. */
            if (InterlockedCompareExchange(&ctx->PendingCauses, 0, 0) != 0) {
                CubeCompleteWaiters(ctx);
            }
            return; /* completed by the DPC, or cancelled */
        }
        break;
    }
    default:
        break;
    }
    WdfRequestCompleteWithInformation(Request, status, information);
}
