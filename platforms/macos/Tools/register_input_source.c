#include <Carbon/Carbon.h>
#include <CoreFoundation/CoreFoundation.h>

#include <stdbool.h>
#include <stdio.h>
#include <string.h>

static void print_status(const char *operation, OSStatus status) {
  if (status != noErr) {
    fprintf(stderr, "%s failed with OSStatus %d\n", operation, (int)status);
  }
}

static TISInputSourceRef copy_input_source_by_id(CFStringRef source_id) {
  const void *keys[] = {kTISPropertyInputSourceID};
  const void *values[] = {source_id};
  CFDictionaryRef filter = CFDictionaryCreate(
      kCFAllocatorDefault, keys, values, 1,
      &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
  if (filter == NULL) {
    return NULL;
  }
  CFArrayRef sources = TISCreateInputSourceList(filter, true);
  CFRelease(filter);
  if (sources == NULL || CFArrayGetCount(sources) == 0) {
    if (sources != NULL) {
      CFRelease(sources);
    }
    return NULL;
  }
  TISInputSourceRef source =
      (TISInputSourceRef)CFRetain(CFArrayGetValueAtIndex(sources, 0));
  CFRelease(sources);
  return source;
}

static OSStatus enable_parent_input_source(TISInputSourceRef source) {
  CFTypeRef bundle_property =
      TISGetInputSourceProperty(source, kTISPropertyBundleID);
  if (bundle_property == NULL ||
      CFGetTypeID(bundle_property) != CFStringGetTypeID()) {
    fprintf(stderr, "input mode has no bundle id for parent lookup\n");
    return paramErr;
  }
  TISInputSourceRef parent =
      copy_input_source_by_id((CFStringRef)bundle_property);
  if (parent == NULL) {
    fprintf(stderr, "input mode parent could not be found\n");
    return paramErr;
  }
  OSStatus status = TISEnableInputSource(parent);
  CFRelease(parent);
  if (status != noErr) {
    print_status("enable parent", status);
  }
  return status;
}

int main(int argc, char **argv) {
  if (argc < 4) {
    fprintf(stderr, "usage: register_input_source APP_PATH SOURCE_ID MODE\n");
    return 64;
  }

  CFURLRef app_url = CFURLCreateFromFileSystemRepresentation(
      kCFAllocatorDefault, (const UInt8 *)argv[1], (CFIndex)strlen(argv[1]), true);
  if (app_url == NULL) {
    fprintf(stderr, "invalid input method path\n");
    return 65;
  }
  OSStatus status = TISRegisterInputSource(app_url);
  CFRelease(app_url);
  if (status != noErr) {
    print_status("TISRegisterInputSource", status);
    return (int)status;
  }

  CFStringRef source_id = CFStringCreateWithCString(
      kCFAllocatorDefault, argv[2], kCFStringEncodingUTF8);
  if (source_id == NULL) {
    fprintf(stderr, "invalid input source id\n");
    return 65;
  }
  TISInputSourceRef source = copy_input_source_by_id(source_id);
  CFRelease(source_id);
  if (source == NULL) {
    fprintf(stderr, "input source was registered but could not be found\n");
    return 66;
  }

  if (strcmp(argv[3], "list") == 0) {
    CFShow(source);
    CFShow(TISGetInputSourceProperty(source, kTISPropertyInputSourceIsEnabled));
    CFShow(TISGetInputSourceProperty(source, kTISPropertyInputSourceIsSelectCapable));
    CFShow(TISGetInputSourceProperty(source, kTISPropertyInputSourceCategory));
    CFShow(TISGetInputSourceProperty(source, kTISPropertyInputSourceType));
    CFShow(TISGetInputSourceProperty(source, kTISPropertyBundleID));
    CFRelease(source);
    return 0;
  }

  if (strcmp(argv[3], "enable") == 0 || strcmp(argv[3], "select") == 0) {
    status = enable_parent_input_source(source);
    if (status == noErr) {
      status = TISEnableInputSource(source);
    }
    if (status == noErr && strcmp(argv[3], "select") == 0) {
      status = TISSelectInputSource(source);
    }
  } else if (strcmp(argv[3], "disable") == 0) {
    status = TISDisableInputSource(source);
  } else {
    fprintf(stderr, "mode must be enable, select, disable, or list\n");
    CFRelease(source);
    return 67;
  }
  CFRelease(source);
  if (status != noErr) {
    print_status(argv[3], status);
    return (int)status;
  }
  printf("%s %s\n", argv[3], argv[2]);
  return 0;
}
