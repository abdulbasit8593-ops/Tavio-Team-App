// Addresses for sample pictures and clips. In the desktop app the app core serves every picture and video by its
// stored name (lib/mediaUrl.ts). A plain browser has no app core, so the sample data (devProject.ts) puts a whole
// address here under each name it hands out. Inside the desktop app this list is always empty.
const addresses = new Map<string, string>();

export function setSampleMedia(name: string, address: string): void {
  addresses.set(name, address);
}

/** The address the sample data gave this name, or undefined when the app core serves it. */
export function sampleMedia(name: string): string | undefined {
  return addresses.size === 0 ? undefined : addresses.get(name);
}
