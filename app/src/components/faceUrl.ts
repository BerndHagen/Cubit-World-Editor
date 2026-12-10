/** An 8 x 8 face as a data URL, drawn large with crisp pixels by CSS: the players panel's and World data's. */
export function faceUrl(rgba: Uint8Array): string {
  const canvas = document.createElement('canvas');
  canvas.width = 8;
  canvas.height = 8;
  canvas.getContext('2d')!.putImageData(new ImageData(new Uint8ClampedArray(rgba), 8, 8), 0, 0);
  return canvas.toDataURL();
}
