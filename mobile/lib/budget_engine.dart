import 'dart:convert';
import 'dart:ffi';
import 'dart:io';

import 'package:ffi/ffi.dart';

DynamicLibrary budgetEngineLibrary() => Platform.isIOS
    ? DynamicLibrary.executable()
    : DynamicLibrary.open('libob_mobile.so');

/// Calls Rust with JSON and releases the result through the native allocator.
///
/// The arena owns the UTF-8 inputs until the call returns. Rust owns the output,
/// so decoding failures must still run the native free function.
Map<String, dynamic> invokeBudgetEngine(
  DynamicLibrary library,
  List<String> input,
  Pointer<Utf8> Function(List<Pointer<Utf8>>) call,
) {
  final free = library
      .lookupFunction<
        Void Function(Pointer<Utf8>),
        void Function(Pointer<Utf8>)
      >('ob_mobile_free');
  return using((arena) {
    final response = call(
      input.map((value) => value.toNativeUtf8(allocator: arena)).toList(),
    );
    try {
      final result =
          jsonDecode(response.toDartString()) as Map<String, dynamic>;
      if (result['error'] case final String message) {
        throw FormatException(message);
      }
      return result;
    } finally {
      free(response);
    }
  });
}

typedef AccountTotals = ({int cleared, int uncleared});

Map<String, AccountTotals>? nativeAccountTotals(
  Map<String, dynamic> accountsAndTransactions,
) {
  if (!Platform.isAndroid && !Platform.isIOS) return null;
  try {
    final library = budgetEngineLibrary();
    final calculate = library
        .lookupFunction<
          Pointer<Utf8> Function(Pointer<Utf8>),
          Pointer<Utf8> Function(Pointer<Utf8>)
        >('ob_mobile_account_totals');
    final result = invokeBudgetEngine(library, [
      jsonEncode(accountsAndTransactions),
    ], (args) => calculate(args.single));
    return result.map(
      (id, row) => MapEntry(id, (
        cleared: row['cleared'] as int,
        uncleared: row['uncleared'] as int,
      )),
    );
  } on FormatException {
    // Older saved or Wi-Fi snapshots can lack fields required by the Rust model.
    return null;
  } on ArgumentError {
    // An older native library can still serve the existing archive operations.
    return null;
  }
}

/// [snapshot] is the budget already encoded as JSON, which callers can keep.
Map<String, dynamic>? nativeMonthSummary(
  String snapshot,
  String month,
  List<Map<String, dynamic>> queue,
) {
  if (!Platform.isAndroid && !Platform.isIOS) return null;
  try {
    final library = budgetEngineLibrary();
    final calculate = library
        .lookupFunction<
          Pointer<Utf8> Function(Pointer<Utf8>, Pointer<Utf8>, Pointer<Utf8>),
          Pointer<Utf8> Function(Pointer<Utf8>, Pointer<Utf8>, Pointer<Utf8>)
        >('ob_mobile_month_summary_with_queue');
    return invokeBudgetEngine(library, [
      snapshot,
      month,
      jsonEncode(queue),
    ], (args) => calculate(args[0], args[1], args[2]));
  } on FormatException {
    return null;
  } on ArgumentError {
    return null;
  }
}
