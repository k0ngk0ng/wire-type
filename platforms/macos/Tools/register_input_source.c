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

static bool input_source_is_enabled(TISInputSourceRef source) {
  CFTypeRef enabled =
      TISGetInputSourceProperty(source, kTISPropertyInputSourceIsEnabled);
  return enabled != NULL && CFGetTypeID(enabled) == CFBooleanGetTypeID() &&
         CFBooleanGetValue((CFBooleanRef)enabled);
}

static OSStatus enable_input_source_if_needed(TISInputSourceRef source,
                                               const char *operation) {
  if (input_source_is_enabled(source)) {
    return noErr;
  }
  OSStatus status = TISEnableInputSource(source);
  if (status != noErr) {
    print_status(operation, status);
  }
  return status;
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
  OSStatus status = enable_input_source_if_needed(parent, "enable parent");
  CFRelease(parent);
  return status;
}

static void print_input_source(TISInputSourceRef source) {
  CFShow(source);
  CFShow(TISGetInputSourceProperty(source,
                                   kTISPropertyInputSourceIsEnableCapable));
  CFShow(TISGetInputSourceProperty(source, kTISPropertyInputSourceIsEnabled));
  CFShow(TISGetInputSourceProperty(source,
                                   kTISPropertyInputSourceIsSelected));
  CFShow(TISGetInputSourceProperty(source,
                                   kTISPropertyInputSourceIsASCIICapable));
  CFShow(
      TISGetInputSourceProperty(source, kTISPropertyInputSourceIsSelectCapable));
  CFShow(TISGetInputSourceProperty(source, kTISPropertyInputSourceCategory));
  CFShow(TISGetInputSourceProperty(source, kTISPropertyInputSourceType));
  CFShow(TISGetInputSourceProperty(source, kTISPropertyBundleID));
  CFShow(TISGetInputSourceProperty(source, kTISPropertyInputSourceID));
  CFShow(TISGetInputSourceProperty(source, kTISPropertyInputModeID));
  CFShow(TISGetInputSourceProperty(source, kTISPropertyLocalizedName));
  CFShow(TISGetInputSourceProperty(source, kTISPropertyInputSourceLanguages));
  CFShow(TISGetInputSourceProperty(source, kTISPropertyIconImageURL));
}

int main(int argc, char **argv) {
  if (argc < 4) {
    fprintf(stderr,
            "usage: register_input_source APP_PATH SOURCE_ID "
            "enable|select|disable|list|current\n");
    return 64;
  }

  if (strcmp(argv[3], "current") == 0) {
    TISInputSourceRef current = TISCopyCurrentKeyboardInputSource();
    if (current == NULL) {
      fprintf(stderr, "current keyboard input source could not be found\n");
      return 66;
    }
    print_input_source(current);
    CFRelease(current);
    return 0;
  }

  if (strcmp(argv[3], "enable") == 0) {
    CFURLRef app_url = CFURLCreateFromFileSystemRepresentation(
        kCFAllocatorDefault, (const UInt8 *)argv[1], (CFIndex)strlen(argv[1]),
        true);
    if (app_url == NULL) {
      fprintf(stderr, "invalid input method path\n");
      return 65;
    }
    OSStatus registration_status = TISRegisterInputSource(app_url);
    CFRelease(app_url);
    if (registration_status != noErr) {
      print_status("TISRegisterInputSource", registration_status);
      return (int)registration_status;
    }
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
    print_input_source(source);
    CFRelease(source);
    return 0;
  }

  OSStatus status = noErr;
  if (strcmp(argv[3], "enable") == 0) {
    status = enable_parent_input_source(source);
    if (status == noErr) {
      status = enable_input_source_if_needed(source, "enable");
    }
  } else if (strcmp(argv[3], "select") == 0) {
    status = TISSelectInputSource(source);
  } else if (strcmp(argv[3], "disable") == 0) {
    if (input_source_is_enabled(source)) {
      status = TISDisableInputSource(source);
    }
  } else {
    fprintf(stderr, "mode must be enable, select, disable, list, or current\n");
    CFRelease(source);
    return 67;
  }
  CFRelease(source);
  if (status != noErr) {
    print_status(argv[3], status);
    return (int)status;
  }
  if (strcmp(argv[3], "enable") == 0) {
    printf("registered %s\n", argv[2]);
  } else {
    printf("%s %s\n", argv[3], argv[2]);
  }
  return 0;
}
