export const MB = 1024 * 1024;

export function sizeLabel(size: number) {
  return size < 1024 ? size + " B" : size < MB ? Math.ceil(size / 1024) + " KB" : (size / MB).toFixed(1) + " MB";
}

export function encode(file: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(reader.error);
    reader.onload = () => {
      const url = String(reader.result);
      resolve(url.slice(url.lastIndexOf(",") + 1));
    };
    reader.readAsDataURL(file);
  });
}
