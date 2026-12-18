// What a compiler that makes programs by itself does with LLVM (see
// `src/native.rs`): the LLVM code of a program, which is text, is made into
// an object file, and LLD links object files into a program.  These are the
// functions that the compiler calls; everything else that it knows of LLVM
// is in this file, which `build.rs` makes a shared library of, together
// with LLVM and LLD.

#include "lld/Common/Driver.h"
#include "llvm/ADT/StringRef.h"
#include "llvm/Config/llvm-config.h"
#include "llvm/Analysis/TargetLibraryInfo.h"
#include "llvm/IR/LLVMContext.h"
#include "llvm/IR/LegacyPassManager.h"
#include "llvm/IR/Module.h"
#include "llvm/IR/Verifier.h"
#include "llvm/IRReader/IRReader.h"
#include "llvm/MC/TargetRegistry.h"
#include "llvm/Passes/PassBuilder.h"
#include "llvm/Support/CodeGen.h"
#include "llvm/Support/FileSystem.h"
#include "llvm/Support/MemoryBuffer.h"
#include "llvm/Support/SourceMgr.h"
#include "llvm/Support/TargetSelect.h"
#include "llvm/Support/raw_ostream.h"
#include "llvm/Target/TargetMachine.h"
#include "llvm/Target/TargetOptions.h"
#include "llvm/TargetParser/Host.h"
#include "llvm/TargetParser/Triple.h"

#include <cstdlib>
#include <cstring>
#include <memory>
#include <optional>
#include <string>
#include <vector>

LLD_HAS_DRIVER(elf)

using namespace llvm;

// A message is handed over as a string that `parles_native_free` frees.
static int said(char **message, const std::string &text) {
  *message = static_cast<char *>(std::malloc(text.size() + 1));
  if (*message)
    std::memcpy(*message, text.c_str(), text.size() + 1);
  return 1;
}

extern "C" void parles_native_free(char *message) { std::free(message); }

// The system that the code is made for: the one that this LLVM was built
// for, which is the one that the compiler runs on.
extern "C" void parles_native_target(char **triple) {
  said(triple, sys::getDefaultTargetTriple());
}

// The version of LLVM.
extern "C" void parles_native_version(char **version) { said(version, LLVM_VERSION_STRING); }

// Writes the object file `path` of the LLVM code `ir`, which is called
// `name`, made as fast as `level` says (0 to 3, as the `-O` of clang).
// Answers 0, or 1 with a message.
//
// The file is, to the byte, the one that `clang -c` writes of the same text
// in a file of that name: the passes and the options here are clang's.
extern "C" int parles_native_object(const char *ir, size_t length, int level, const char *name_of,
                                    const char *path, char **message) {
  InitializeNativeTarget();
  InitializeNativeTargetAsmPrinter();
  InitializeNativeTargetAsmParser();

  std::string name = sys::getDefaultTargetTriple();
  Triple triple(name);
  std::string error;
  const Target *target = TargetRegistry::lookupTarget(name, error);
  if (!target)
    return said(message, error);
  CodeGenOptLevel speed = level <= 0   ? CodeGenOptLevel::None
                          : level == 1 ? CodeGenOptLevel::Less
                          : level == 2 ? CodeGenOptLevel::Default
                                       : CodeGenOptLevel::Aggressive;
  // (no processor in particular: the program runs on any of the kind)
  const char *cpu = triple.getArch() == Triple::x86_64 ? "x86-64" : "generic";
  // (as clang has them, so that the code is what clang makes of the text)
  TargetOptions options;
  options.MCOptions.MCRelaxAll = level <= 0;
  options.EmitAddrsig = true;
  std::unique_ptr<TargetMachine> machine(target->createTargetMachine(
      name, cpu, "", options, Reloc::PIC_, std::nullopt, speed));
  if (!machine)
    return said(message, "LLVM has no code generator for " + name);

  LLVMContext context;
  SMDiagnostic problem;
  std::string layout = machine->createDataLayout().getStringRepresentation();
  // (the reader wants the text to end with a 0, so it is given its own)
  std::unique_ptr<MemoryBuffer> text = MemoryBuffer::getMemBufferCopy(StringRef(ir, length), name_of);
  std::unique_ptr<Module> module =
      parseIR(text->getMemBufferRef(), problem, context,
              ParserCallbacks([&](StringRef, StringRef) -> std::optional<std::string> {
                return layout;
              }));
  if (!module) {
    std::string said_of_it;
    raw_string_ostream out(said_of_it);
    problem.print("the LLVM code", out, false);
    return said(message, out.str());
  }
  module->setTargetTriple(name);
  module->setDataLayout(machine->createDataLayout());

  // (as clang has them: loops are unrolled from -O2 on)
  PipelineTuningOptions tuning;
  tuning.LoopUnrolling = level > 1;
  tuning.LoopInterleaving = level > 1;
  PassBuilder builder(machine.get(), tuning);
  LoopAnalysisManager loops;
  FunctionAnalysisManager functions;
  CGSCCAnalysisManager components;
  ModuleAnalysisManager modules;
  functions.registerPass([&] { return TargetLibraryAnalysis(TargetLibraryInfoImpl(triple)); });
  builder.registerModuleAnalyses(modules);
  builder.registerCGSCCAnalyses(components);
  builder.registerFunctionAnalyses(functions);
  builder.registerLoopAnalyses(loops);
  builder.crossRegisterProxies(loops, functions, components, modules);
  OptimizationLevel passes = level <= 0   ? OptimizationLevel::O0
                             : level == 1 ? OptimizationLevel::O1
                             : level == 2 ? OptimizationLevel::O2
                                          : OptimizationLevel::O3;
  ModulePassManager pipeline = level <= 0 ? builder.buildO0DefaultPipeline(passes)
                                          : builder.buildPerModuleDefaultPipeline(passes);
  pipeline.run(*module, modules);

  std::error_code failed;
  raw_fd_ostream file(path, failed, sys::fs::OF_None);
  if (failed)
    return said(message, std::string(path) + ": " + failed.message());
  legacy::PassManager generator;
  generator.add(new TargetLibraryInfoWrapperPass(TargetLibraryInfoImpl(triple)));
  if (machine->addPassesToEmitFile(generator, file, nullptr, CodeGenFileType::ObjectFile))
    return said(message, "LLVM cannot write an object file for " + name);
  generator.run(*module);
  file.flush();
  if (file.has_error())
    return said(message, std::string(path) + ": " + file.error().message());
  return 0;
}

// Links, as the linker `ld.lld` would with the `count` arguments `arguments`
// (the first is the linker's name).  Answers 0, with what the linker
// printed if it was asked to print something, or 1 with what it said.
extern "C" int parles_native_link(const char *const *arguments, size_t count, char **message) {
  std::vector<const char *> given(arguments, arguments + count);
  std::string printed, complaints;
  raw_string_ostream out(printed), err(complaints);
  const lld::DriverDef drivers[] = {{lld::Gnu, &lld::elf::link}};
  lld::Result result = lld::lldMain(given, out, err, drivers);
  if (result.retCode == 0) {
    if (!out.str().empty())
      said(message, out.str());
    return 0;
  }
  return said(message, err.str());
}
