export interface BlobDownloadResponse {
  data: Blob;
  headers: {
    'content-disposition'?: string;
  };
}

const decodeFilename = (value: string) => {
  try {
    return decodeURIComponent(value);
  } catch {
    return value;
  }
};

export const resolveDownloadFilename = (
  contentDisposition: string | undefined,
  fallbackFilename: string,
) => {
  if (!contentDisposition) {
    return fallbackFilename;
  }

  const encodedFilename = /filename\*\s*=\s*UTF-8''([^;]+)/i.exec(contentDisposition)?.[1];
  if (encodedFilename) {
    return decodeFilename(encodedFilename.trim().replace(/^"|"$/g, ''));
  }

  const plainFilename = /filename\s*=\s*"?([^";]+)"?/i.exec(contentDisposition)?.[1];
  return plainFilename?.trim() || fallbackFilename;
};

export const downloadBlobResponse = (
  response: BlobDownloadResponse,
  fallbackFilename: string,
) => {
  const filename = resolveDownloadFilename(
    response.headers['content-disposition'],
    fallbackFilename,
  );
  const url = window.URL.createObjectURL(response.data);
  const link = document.createElement('a');
  link.href = url;
  link.download = filename;
  document.body.appendChild(link);
  link.click();
  link.remove();
  window.URL.revokeObjectURL(url);
};
