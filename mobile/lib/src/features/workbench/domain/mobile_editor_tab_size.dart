const defaultMobileEditorTabSize = 4;
const minMobileEditorTabSize = 1;
const maxMobileEditorTabSize = 8;

int normalizeMobileEditorTabSize(int value) =>
    value.clamp(minMobileEditorTabSize, maxMobileEditorTabSize);
const mobileEditorTabSizeKey = 'alera.mobile.editor.tabSize';
