export const REGIONS = ["EU", "US", "APAC", "LATAM"];
export const STATUSES = ["paid", "paid", "pending", "cancelled"];

export function generateOrders(count) {
  const arr = new Array(count);
  for (let i = 0; i < count; i++) {
    const itemCount = (i % 3) + 1;
    const items = new Array(itemCount);
    for (let j = 0; j < itemCount; j++) {
      items[j] = {
        sku: `SKU-${String((i + j * 7) % 90).padStart(3, "0")}`,
        qty: (j % 3) + 1,
        price: Number((5.5 + ((i + j * 13) % 40)).toFixed(2)),
      };
    }
    arr[i] = {
      id: `ORD-${String(i).padStart(6, "0")}`,
      customerId: `C-${String(i % 2000).padStart(4, "0")}`,
      region: REGIONS[i % 4],
      status: STATUSES[i % 4],
      total: Number((15 + ((i * 737) % 48500) / 100).toFixed(2)),
      items,
    };
  }
  return arr;
}
